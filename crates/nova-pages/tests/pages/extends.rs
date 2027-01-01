//! Extensions of Chrome, with one that is made up here. What it says stands in the title of the page, or comes to our site.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use nova_pages::extension::{OFFERS, door, unpack};
use nova_pages::*;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowExW, GetWindowRect, GetWindowThreadProcessId, MSG, PM_REMOVE, PeekMessageW,
    PostMessageW, SW_SHOWNOACTIVATE, ShowWindow, WA_INACTIVE, WM_ACTIVATE,
};
use windows::core::w;

use crate::keys::KEYS;
use crate::signs::{TRICKS, leaks};
use crate::site::Touch;
use crate::world::{Data, Room, World};

const FILES: [(&str, &str); 7] = [
    (
        "manifest.json",
        r#"{ // Ours.
        "manifest_version": 3, "name": "Paper Hat", "version": "1.2", "options_ui": { "page": "own.html" },
        "permissions": ["storage", "tabs", "declarativeNetRequest"], "host_permissions": ["<all_urls>"],
        "web_accessible_resources": [{ "resources": ["own.html"], "matches": ["<all_urls>"] }],
        "background": { "service_worker": "back.js" },
        "content_scripts": [{ "matches": ["<all_urls>"], "js": ["in.js"] }],
        "declarative_net_request": { "rule_resources": [{ "id": "out", "enabled": true, "path": "out.json" }] },
        "action": { "default_popup": "small.html" } }"#,
    ),
    (
        "out.json",
        r#"[{ "id": 1, "priority": 1, "action": { "type": "block" }, "condition": { "urlFilter": "/words?ad" } },
        { "id": 2, "priority": 1, "action": { "type": "redirect", "redirect": { "extensionPath": "/own.html" } },
          "condition": { "urlFilter": "/words?blocked", "resourceTypes": ["main_frame"] } }]"#,
    ),
    (
        "back.js",
        "chrome.runtime.onMessage.addListener((what, from, say) => {
          (async () => {
            if (what === 'own') return chrome.runtime.openOptionsPage();
            if (what === 'front') return chrome.tabs.query({ active: true, lastFocusedWindow: true }, async ([tab]) =>
              say((await fetch(new URL(`/back?${encodeURIComponent(tab.url.split('/').pop())}`, tab.url))).status));
            if (from.tab.url.endsWith('#hello')) chrome.tabs.create({ url: 'own.html' });
            const { times = 0 } = await chrome.storage.local.get();
            await chrome.storage.local.set({ times: times + 1 });
            say(`hat ${times}`);
          })();
          return true;
        });",
    ),
    (
        "in.js",
        "for (const it of document.querySelectorAll('input[type=password]')) {
          it.value = 'tiger-4711';
          it.dispatchEvent(new Event('input', { bubbles: true }));
        }
        // As a password manager shows its list at the field, with the keyboard in it. Most hide it from the site.
        if (['#list', '#hidden'].includes(location.hash)) {
          const list = Object.assign(document.createElement('iframe'), { src: chrome.runtime.getURL('own.html') });
          const at = document.createElement('div');
          document.body.append(at);
          (location.hash === '#list' ? at : at.attachShadow({ mode: 'closed' })).append(list);
          list.focus();
          document.body.append(Object.assign(document.createElement('p'), { id: 'has', textContent: document.activeElement.localName }));
        }
        chrome.runtime.sendMessage('who').then(async (said) => {
          const came = (what) => fetch(what).then(() => 'came', () => 'kept out');
          if (location.pathname === '/words') said += ` ${await came('/words?good')} ${await came('/words?ad')}`;
          document.title = said;
        });",
    ),
    ("own.html", "<title>its own</title><p>Words of its own"),
    ("small.html", "<!doctype html><style>body { margin: 0; width: 210px; height: 90px }</style><script src=small.js></script><body>"),
    (
        "small.js",
        "(async () => {
          const [tab] = await chrome.tabs.query({ active: true, currentWindow: true }), all = await chrome.tabs.query({});
          await fetch(new URL(`/small?${encodeURIComponent(tab.url.split('/').pop())}-of-${all.length}`, tab.url));
          await chrome.runtime.sendMessage('front');
          const does = new URL(tab.url).hash;
          if (does === '#opens') chrome.tabs.create({ url: new URL('/icon', tab.url).href });
          if (does === '#own') chrome.runtime.sendMessage('own');
          if (does === '#settings') chrome.runtime.openOptionsPage();
          if (does === '#edge') chrome.tabs.create({ url: 'edge://settings' });
          if (does === '#closes') window.close();
        })();",
    ),
];

/// As the window adds it: unpacked into the folder of Nova, and on.
fn added(data: &Path) -> Vec<(String, PathBuf)> {
    adds(data, &FILES)
}

fn adds(data: &Path, files: &[(&str, &str)]) -> Vec<(String, PathBuf)> {
    let (from, all) = (data.join("hat"), data.join("extensions"));
    for folder in [&from, &all] {
        std::fs::create_dir_all(folder).expect("a folder");
    }
    files.iter().for_each(|(name, words)| std::fs::write(from.join(name), words).expect("a file"));
    let it = unpack(&from, &all.join("new")).expect("one that can be read");
    let to = all.join(&it.key);
    std::fs::rename(all.join("new"), &to).expect("its place");
    vec![(it.key, to)]
}

fn on(w: &World, all: &[(String, PathBuf)]) {
    w.pages.extensions(all, |key| panic!("{key} does not start"));
}

/// Whatever it said on this page.
fn hat(w: &World, page: PageId) -> Option<String> {
    let news = w.news.borrow();
    news.iter().rev().find_map(|(id, news)| match news {
        News::Title(it) if *id == page && it.starts_with("hat ") => Some(it.clone()),
        _ => None,
    })
}

fn wears(w: &World, path: &str) -> (PageId, String) {
    let page = w.open_as(Profile::Mine, path);
    w.until("the extension to write", || hat(w, page).is_some());
    (page, hat(w, page).expect("it"))
}

/// Its small window, wherever it lies.
fn small() -> Option<HWND> {
    let mut last = None;
    // SAFETY: these only ask.
    unsafe {
        while let Ok(it) = FindWindowExW(None, last, w!("nova-extension"), None) {
            let mut whose = 0;
            GetWindowThreadProcessId(it, Some(&mut whose));
            if whose == std::process::id() {
                return Some(it);
            }
            last = Some(it);
        }
    }
    None
}

#[test]
fn an_extension_works_in_the_persons_pages_and_never_in_an_agents() {
    let data = Data::new();
    let w = World::new(data.path());
    let all = added(data.path());
    on(&w, &all);
    // From the first page on, and what it keeps out stays out.
    let (page, said) = wears(&w, "/words");
    assert_eq!(said, "hat 0 came kept out");
    // A page of an agent has none. Where the person lets it use their sign-in it works with all that is in their browser.
    let its = w.open("/count");
    w.wait(Duration::from_secs(1));
    assert_eq!(hat(&w, its), None);
    w.pages.sites(vec![(site_of(&w.site.at("/")).expect("a site"), true)]);
    w.until("the person's sign-in", || w.heard(its, |n| *n == News::AsPerson(true)));
    w.until("the extension to write", || hat(&w, its).is_some());
    assert!(w.does(its, "return look()").contains("the person's own sign-in"));
    w.pages.sites(Vec::<(String, Agents)>::new());
    w.until("its own again", || w.heard(its, |n| *n == News::AsPerson(false)));
    w.news.borrow_mut().clear();
    w.wait(Duration::from_secs(1));
    assert_eq!(hat(&w, its), None);
    // And an agent never gets to a page of the person's that has one.
    let ended: Rc<RefCell<Option<Answer>>> = Rc::default();
    let into = ended.clone();
    let ask =
        Ask { by: w.agent, want: Want::Look { all: true, picture: true }, limit: Duration::from_secs(5), alone: None };
    w.pages.ask(page, ask, move |answer| *into.borrow_mut() = Some(answer));
    let answer = ended.take().expect("no, at once");
    assert_eq!((answer.end, &*answer.text, answer.pictures.len()), (End::Failed, "This page is the person's own.", 0));
    // Off: the next page is as it was made. On again it knows what it kept.
    on(&w, &[]);
    w.wait(Duration::from_millis(500));
    let plain = w.open_as(Profile::Mine, "/count");
    w.wait(Duration::from_secs(1));
    assert_eq!(hat(&w, plain), None);
    on(&w, &all);
    assert_eq!(wears(&w, "/count").1, "hat 2");
}

#[test]
fn an_agent_never_comes_to_a_page_of_an_extension_or_of_the_engine() {
    let data = Data::new();
    let w = World::new(data.path());
    let all = added(data.path());
    on(&w, &all);
    let own = format!("{}own.html", door(&all[0].0));
    // For the person each of these ways is open.
    let mine = w.open_as(Profile::Mine, "/words?blocked");
    w.until("its own page", || w.heard(mine, |n| *n == News::Title("its own".into())));
    w.pages.sites(vec![(site_of(&w.site.at("/")).expect("a site"), true)]);
    let page = w.open("/count");
    for to in [&*own, "edge://settings"] {
        let leads = w.site.at(&format!("/leads?{to}"));
        assert!(w.fails(page, &format!(r#"goto("{to}")"#)).contains("is not an address an agent can open"));
        for way in
            [r#"press("Link")"#, r#"press("Beside")"#, r#"press("Opens")"#, r#"press("Goes")"#, r#"goto("{on}")"#]
        {
            let way = way.replace("{on}", &w.site.at(&format!("/leads-on?{to}")));
            w.does(page, &format!(r#"goto("{leads}")"#));
            w.asks(page, &way);
            w.wait(Duration::from_millis(700));
            let said = w.asks(page, "pause(0.1); return look({ all: true })").1;
            assert!(!said.contains("ords of its own"), "{way} to {to}: {said}");
        }
    }
    // The extension itself leads there from what it keeps out.
    w.asks(page, &format!(r#"goto("{}")"#, w.site.at("/words?blocked")));
    let theirs = |address: &str| ["chrome-extension:", "edge:"].iter().any(|it| address.starts_with(it));
    let came = |(id, news): &(PageId, News)| match news {
        News::Address(address) => *id != mine && theirs(address),
        News::Opened { address, .. } => theirs(address),
        _ => false,
    };
    let came: Vec<_> = w.news.borrow().iter().filter(|it| came(it)).map(|it| format!("{it:?}")).collect();
    assert!(came.is_empty(), "{came:?}");
}

#[test]
fn an_agent_reads_no_password_that_an_extension_filled_in() {
    let data = Data::new();
    let w = World::new(data.path());
    on(&w, &added(data.path()));
    w.pages.sites(vec![(site_of(&w.site.at("/")).expect("a site"), true)]);
    let page = w.open("/count");
    let again = |path: &str| w.does(page, &format!(r#"goto("{}"); pause(0.7)"#, w.site.at(path)));
    // It may lie there for the agent to send, so a site that turns it round gives it away. What the person wrote goes before.
    for program in TRICKS.into_iter().filter(|it| !it.contains("Backwards") && !it.contains("Dots")) {
        again("/tricks");
        let (_, said, _) = w.asks(page, program);
        assert!(!leaks(&said), "{program}\n{said}");
        w.pages.answer(page, true, None);
    }
    // It was there all the time, and goes where the agent sends it.
    assert!(w.site.heard("", "/took?tiger"), "{:?}", w.site.asked());
    for reads in ["look({ all: true })", "read()", r#"readAll("button").join()"#] {
        again("/careless");
        let (_, said, _) = w.asks(page, &format!(r#"press("Sign in"); waitFor("You wrote"); return {reads}"#));
        assert!(!leaks(&said) && said.contains("(hidden)"), "{reads}\n{said}");
    }
    // Before the agent did anything there, in a page that never saw it.
    let fresh = w.open("/hurries");
    let on = |n: &News| matches!(n, News::Address(it) if it.contains("/went-on"));
    w.until("it to go on by itself", || w.heard(fresh, on));
    let (_, said, _) = w.asks(fresh, r#"waitFor("You wrote"); return look({ all: true }) + read()"#);
    assert!(!leaks(&said) && said.contains("p=(hidden)"), "{said}");
    let shown = w.news.borrow().iter().any(|(_, n)| matches!(n, News::Address(it) | News::Title(it) if leaks(it)));
    assert!(!shown, "the window writes addresses and titles down");
}

/// By a press on its sign and on its list, and from its small window. Nothing before a press, and again after a restart.
#[test]
fn a_password_manager_fills_in_when_the_person_presses() {
    let data = Data::new();
    let all = adds(data.path(), &KEYS);
    // SAFETY: before this thread has any window.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let title = |w: &World, page: PageId, is: &str| w.heard(page, |n| matches!(n, News::Title(it) if it == is));
    for (path, first, has) in [("/login#new", true, "true"), ("/login", false, "true")] {
        let w = World::new(data.path());
        let room = Room::new(w.window);
        on(&w, &all);
        let page = w.open_as(Profile::Mine, path);
        w.pages.place(page, room.place([0, 0, 700, 500], 1.0, false));
        w.looks(page);
        w.until("its sign, and nothing filled in", || title(&w, page, &format!("keys {has} 0")));
        if first {
            w.touch(page, Touch::Key("Enter".into()));
            w.until("its list", || w.site.asked().iter().any(|it| it.contains("listed-true")));
            w.wait(Duration::from_millis(500));
            w.touch(page, Touch::Key("Enter".into()));
        } else {
            w.pages.press_extension(page, &all[0].0);
        }
        w.until("it to fill in", || title(&w, page, "keys filled 10"));
        // What the window writes down has no word of it.
        assert!(!w.news.borrow().iter().any(|(_, n)| matches!(n, News::Address(it) | News::Title(it) if leaks(it))));
    }
}

/// What stands on the screen in this window, as a file, and how many colours it has.
fn drawn(window: HWND) -> (Vec<u8>, usize) {
    let mut at = RECT::default();
    // SAFETY: a live window of this thread, and the picture is as large as the buffer it is read into.
    unsafe {
        GetWindowRect(window, &raw mut at).expect("its place");
        let (wide, high) = (at.right - at.left, at.bottom - at.top);
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let picture = CreateCompatibleBitmap(screen, wide, high);
        let old = SelectObject(memory, picture.into());
        let copied = BitBlt(memory, 0, 0, wide, high, Some(screen), at.left, at.top, SRCCOPY);
        let head = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: wide,
            biHeight: -high,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut about = BITMAPINFO { bmiHeader: head, ..Default::default() };
        let mut dots = vec![0u32; (wide * high) as usize];
        let to = Some(dots.as_mut_ptr().cast());
        let lines = GetDIBits(memory, picture, 0, high as u32, to, &mut about, DIB_RGB_COLORS);
        SelectObject(memory, old);
        _ = DeleteObject(picture.into());
        _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        assert!(copied.is_ok() && lines == high, "no picture of it");
        let mut file = b"BM".to_vec();
        [54 + dots.len() as u32 * 4, 0, 54, 40, wide as u32, (-high) as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0]
            .iter()
            .for_each(|it: &u32| file.extend(it.to_le_bytes()));
        dots.iter().for_each(|it| file.extend(it.to_le_bytes()));
        (file, dots.iter().collect::<std::collections::HashSet<_>>().len())
    }
}

/// The one of the list itself, as its maker published it, without an account: it starts, and its small window stands at the
/// page and shows something, also after a restart.
#[test]
#[ignore = "fetches it from its maker, and it speaks to its maker by itself"]
fn bitwarden_starts_and_opens_its_small_window_also_after_a_restart() {
    let data = Data::new();
    let offer = OFFERS.iter().find(|it| it.name.starts_with("Bitwarden")).expect("it is offered");
    let (file, all) = (data.path().join("it.zip"), data.path().join("extensions"));
    std::fs::create_dir_all(&all).expect("a folder");
    let got =
        std::process::Command::new("curl").args(["-fsSL", "--retry", "3", "-o"]).arg(&file).arg(offer.from).status();
    assert!(got.is_ok_and(|it| it.success()), "it did not come");
    assert!(offer.is(&std::fs::read(&file).expect("its file")), "it is another one than the one that is offered");
    let it = unpack(&file, &all.join("new")).expect("one that can be read");
    let to = all.join(&it.key);
    std::fs::rename(all.join("new"), &to).expect("its place");
    let all = vec![(it.key, to)];
    // SAFETY: before this thread has any window.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    for time in ["first", "again"] {
        let w = World::new(data.path());
        let room = Room::new(w.window);
        // Its small window comes up only where somebody sees the page.
        // SAFETY: our own window.
        _ = unsafe { ShowWindow(w.window, SW_SHOWNOACTIVATE) };
        on(&w, &all);
        let page = w.open_as(Profile::Mine, "/login");
        w.pages.place(page, room.place([0, 0, 900, 700], 1.0, false));
        w.looks(page);
        w.wait(Duration::from_secs(8));
        w.pages.press_extension(page, &all[0].0);
        w.until("its window", || small().is_some());
        let mut last = (vec![], 0);
        w.until("something in it", || {
            last = small().map(drawn).unwrap_or_default();
            last.1 > 50
        });
        w.wait(Duration::from_secs(5));
        let window = small().expect("it stays");
        last = drawn(window);
        println!("{time}: {} colours", last.1);
        for (_, news) in &*w.news.borrow() {
            if let News::Opened { address, .. } = news {
                println!("{time}: it opened {address}");
            }
        }
        if let Some(folder) = std::env::var_os("NOVA_PICTURES").map(PathBuf::from) {
            std::fs::create_dir_all(&folder).expect("a folder for pictures");
            std::fs::write(folder.join(format!("bitwarden-{time}.bmp")), &last.0).expect("a picture is kept");
        }
        assert!(last.1 > 50, "{time}: nothing stands in it");
    }
}

/// The names in a vault stand there, and a press fills in. It is for the person alone.
#[test]
fn what_an_extension_shows_in_a_page_is_not_there_for_an_agent() {
    let data = Data::new();
    let w = World::new(data.path());
    on(&w, &added(data.path()));
    w.pages.sites(vec![(site_of(&w.site.at("/")).expect("a site"), true)]);
    // Nova lets nothing of an extension load into it, so this holds also where that wall falls.
    let page = w.open("/count#list");
    w.until("the extension to write", || hat(&w, page).is_some());
    w.wait(Duration::from_secs(1));
    let all = r#"look({ all: true }) + read() + readAll("p").join()"#;
    assert_eq!(w.does(page, r#"return readAll("iframe").length"#), "1", "the list is there");
    assert!(!w.does(page, &format!("return {all}")).contains("ords of its own"));
    let why = w.fails(page, r#"press("Words of its own")"#);
    assert!(!why.contains("own.html"), "{why}");
    let why = w.fails(page, r#"press("css=iframe")"#);
    assert!(why.contains("Nothing was pressed: an extension of the person"), "{why}");
    assert!(w.fails(page, "picture()").contains("There is no picture"));
    let keys = |page| w.asks(page, r#"waitFor("css=#has"); say(read("css=#has")); key("Enter")"#);
    let (end, why, _) = keys(page);
    assert!(end == End::Failed && why.contains("the keyboard is in what an extension"), "{end:?} {why}");
    let page = w.open("/count#hidden");
    w.until("the extension to write", || hat(&w, page).is_some());
    w.wait(Duration::from_secs(1));
    assert!(!w.does(page, &format!("return {all}")).contains("ords of its own"));
    assert!(w.fails(page, "picture()").contains("There is no picture"));
    let (end, why, _) = keys(page);
    assert!(end == End::Failed && why.contains("the keyboard is in what an extension"), "{end:?} {why}");
    // Where there is none everything is as ever.
    w.does(page, &format!(r#"goto("{}"); key("Escape")"#, w.site.at("/")));
    let (_, said, pictures) = w.asks(page, "picture()");
    assert_eq!((&*said, pictures), ("", 1));
}

/// It counts from the next press on, and not from the next start of Nova.
#[test]
fn an_extension_that_is_added_while_an_agent_works_is_known_at_once() {
    let data = Data::new();
    let w = World::new(data.path());
    w.pages.sites(vec![(site_of(&w.site.at("/")).expect("a site"), true)]);
    let page = w.open("/count#list");
    assert_eq!(w.does(page, r#"press("Add"); return read("css=#n")"#), "1");
    assert_eq!(w.asks(page, "picture()").2, 1);
    on(&w, &added(data.path()));
    // It writes into the next page that comes.
    let again = format!(r#"goto("{}"); goto("{}")"#, w.site.at("/"), w.site.at("/count#list"));
    w.until("the extension to write", || {
        w.does(page, &again);
        w.wait(Duration::from_millis(500));
        hat(&w, page).is_some()
    });
    w.wait(Duration::from_secs(1));
    assert!(w.fails(page, r#"press("css=iframe")"#).contains("an extension of the person"));
    assert!(w.fails(page, "picture()").contains("There is no picture"));
    assert_eq!(w.does(page, r#"press("Add"); return read("css=#n")"#), "1");
}

/// The middle of twenty, in milliseconds.
fn middle(w: &World, page: PageId, program: &str) -> f64 {
    let mut all: Vec<_> = (0..20)
        .map(|_| {
            let began = std::time::Instant::now();
            w.asks(page, program);
            began.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    all.sort_by(f64::total_cmp);
    all[10]
}

/// Where the time of a press by name goes on a page of ten thousand parts.
#[test]
#[ignore = "it only measures"]
fn what_a_press_by_name_costs_beside_one_by_path() {
    let data = Data::new();
    let w = World::new(data.path());
    let page = w.open("/many");
    w.wait(Duration::from_secs(3));
    let said: String = [r#"press("Add")"#, r#"press("css=button")"#, "look({ all: true })", r#"read("css=#n")"#]
        .iter()
        .map(|program| format!("| `{program}` | {:.0} |\n", middle(&w, page, program)))
        .collect();
    println!("{said}");
    if let Some(folder) = std::env::var_os("NOVA_PICTURES").map(PathBuf::from) {
        std::fs::create_dir_all(&folder).expect("a folder");
        std::fs::write(folder.join("press.md"), said).expect("it is kept");
    }
}

/// What a press and a picture take on a page of ten thousand parts, the middle of twenty. `NOVA_PICTURES`: a folder for it.
#[test]
#[ignore = "it only measures"]
fn what_it_costs_to_look_for_extensions() {
    let mut said = String::from("| | press ms | picture ms |\n|---|---|---|\n");
    for (name, extension, path) in [
        ("no extension", false, "/many"),
        ("one that shows nothing", true, "/many"),
        ("one that shows", true, "/many#list"),
    ] {
        let data = Data::new();
        let w = World::new(data.path());
        if extension {
            on(&w, &added(data.path()));
        }
        w.pages.sites(vec![(site_of(&w.site.at("/")).expect("a site"), true)]);
        let page = w.open(path);
        w.wait(Duration::from_secs(3));
        assert_eq!(hat(&w, page).is_some(), extension);
        let middle = |program: &str| middle(&w, page, program);
        said += &format!("| {name} | {:.0} | {:.0} |\n", middle(r#"press("Add")"#), middle("picture()"));
        assert_eq!(w.does(page, r#"return read("css=#n")"#), "20");
    }
    println!("{said}");
    if let Some(folder) = std::env::var_os("NOVA_PICTURES").map(PathBuf::from) {
        std::fs::create_dir_all(&folder).expect("a folder");
        std::fs::write(folder.join("cost.md"), said).expect("it is kept");
    }
}

#[test]
fn an_extension_opens_its_window_at_the_page_and_pages_beside_it() {
    // As Nova itself is. The engine makes no window for a program that does not know how large a point is.
    // SAFETY: before this thread has any window.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let data = Data::new();
    let w = World::new(data.path());
    let room = Room::new(w.window);
    let all = added(data.path());
    let key = &all[0].0;
    on(&w, &all);
    // At the page of an agent nothing comes up, whoever presses, though it has them too: it is there as the person.
    w.pages.sites(vec![(site_of(&w.site.at("/")).expect("a site"), true)]);
    let agents = w.open("/count");
    w.pages.place(agents, room.place([0, 0, 700, 500], 1.0, false));
    w.pages.press_extension(agents, key);
    w.wait(Duration::from_millis(500));
    assert!(small().is_none());
    w.pages.place(agents, None);
    wears(&w, "/count#other");
    // Nobody has a page in front of them: nothing opens by itself, as many do to say hello.
    wears(&w, "/count#hello");
    w.wait(Duration::from_millis(700));
    assert!(!w.news.borrow().iter().any(|(_, news)| matches!(news, News::Opened { .. })));
    for (does, opens) in [
        ("rests", None),
        ("closes", None),
        ("edge", None),
        ("opens", Some(w.site.at("/icon"))),
        ("own", Some(format!("{}own.html", door(key)))),
        ("settings", Some(format!("{}own.html", door(key)))),
    ] {
        w.news.borrow_mut().clear();
        let (page, _) = wears(&w, &format!("/count#{does}"));
        w.pages.place(page, room.place([0, 0, 700, 500], 1.0, false));
        // Another one beside it, which came later.
        let (beside, _) = wears(&w, "/count#beside");
        w.pages.place(beside, room.place([700, 0, 300, 500], 1.0, false));
        w.wait(Duration::from_millis(300));
        // A page that is awake has one, in which nothing is ever drawn.
        let before = w.windows_on_a_screen();
        w.pages.press_extension(page, key);
        // It is told of the page at which it hangs, and not of itself.
        w.until("its word", || w.site.asked().iter().any(|it| it.contains(&format!("/small?count%23{does}"))));
        // So is what runs behind it.
        w.until("its other word", || w.site.asked().iter().any(|it| it.contains(&format!("/back?count%23{does}"))));
        if does == "rests" {
            // The two in front, the two from before and the agent's, for it does not count itself.
            assert!(w.site.asked().iter().any(|it| it.contains("rests-of-5")), "{:?}", w.site.asked());
            let window = small().expect("its window");
            let mut at = RECT::default();
            // SAFETY: a live window of this thread.
            let size = || unsafe {
                GetWindowRect(window, &raw mut at).expect("its place");
                (at.right - at.left, at.bottom - at.top)
            };
            let mut size = size;
            w.until("its size", || size() == (210, 90));
            assert_eq!(w.windows_on_a_screen(), before, "nobody sees that page, so nothing comes up");
            // The person pressed somewhere else, and there its name again before that window is gone. The new one stays.
            // SAFETY: as above.
            let elsewhere = |it| unsafe {
                PostMessageW(Some(it), WM_ACTIVATE, WPARAM(WA_INACTIVE as usize), LPARAM(0)).expect("a word to it");
                let mut said = MSG::default();
                while PeekMessageW(&raw mut said, Some(it), 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&raw const said);
                }
            };
            elsewhere(window);
            w.pages.press_extension(page, key);
            w.wait(Duration::from_secs(1));
            elsewhere(small().expect("the new one"));
        }
        if let Some(opens) = &opens {
            let opened =
                || w.heard(page, |n| matches!(n, News::Opened { address, behind: false, .. } if address == opens));
            w.until(&format!("{opens} beside it"), opened);
        }
        w.until(&format!("the end of its window after {does}"), || small().is_none());
        w.wait(Duration::from_millis(500));
        assert_eq!(w.heard(page, |n| matches!(n, News::Opened { .. })), opens.is_some(), "{does}");
        // A window of Edge would be one of its own programs'.
        assert_eq!(w.windows_on_a_screen(), before, "{does}");
        w.pages.close(beside);
        w.pages.close(page);
    }
}

#[test]
fn what_an_extension_keeps_lasts_until_it_is_removed() {
    let data = Data::new();
    let all = added(data.path());
    let begins = |knows: &str| {
        let w = World::new(data.path());
        on(&w, &all);
        // A tab with a page of its own comes back too.
        let its = w.pages.open(Profile::Mine, &format!("{}own.html", door(&all[0].0)));
        w.until("its own page", || w.heard(its, |n| *n == News::Title("its own".into())));
        assert_eq!(wears(&w, "/count").1, knows);
        w.wait(Duration::from_secs(1));
        w
    };
    drop(begins("hat 0"));
    let w = begins("hat 1");
    on(&w, &[]);
    w.pages.forget_extension(&all[0].0);
    w.wait(Duration::from_secs(1));
    drop(w);
    begins("hat 0");
}

#[test]
fn an_extension_that_cannot_start_says_so_and_no_page_waits_for_it() {
    let data = Data::new();
    let w = World::new(data.path());
    let folder = data.path().join("extensions/broken");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(folder.join("manifest.json"), "no manifest").expect("a file");
    let said: Rc<RefCell<Vec<String>>> = Rc::default();
    let into = said.clone();
    w.pages.extensions(&[("broken".into(), folder)], move |key| into.borrow_mut().push(key.into()));
    w.open_as(Profile::Mine, "/count");
    assert_eq!(*said.borrow(), ["broken"]);
}
