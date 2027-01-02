//! What an agent and a person can do with a page, on real pages from a site on this computer.
#![cfg(windows)]

mod agent;
mod alone;
mod alone_tries;
mod asks;
mod away;
mod back;
#[cfg(windows)]
mod broken;
mod extends;
mod far;
mod files;
mod hangs;
mod keys;
mod loads;
mod makes;
mod rest;
mod shut;
mod signs;
mod site;
#[path = "../mac/speed.rs"]
mod speed;
mod whose;
mod world;

use std::time::Duration;

use agent::{sleeps, slow_program};
use nova_pages::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL};
use world::{ACCOUNT, Room, World};

fn world() -> (tempfile::TempDir, World) {
    let data = tempfile::tempdir().expect("a folder");
    let world = World::new(data.path());
    (data, world)
}

#[test]
fn keeping_sign_ins_leaves_quit_for_the_window() {
    use windows::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, PostQuitMessage, WM_QUIT};

    let (_data, w) = world();
    w.open_as(Profile::Mine, "/count");
    // SAFETY: only this test thread uses its queue.
    unsafe { PostQuitMessage(37) };
    drop(w.pages);
    let mut message = MSG::default();
    // SAFETY: the same queue, without waiting forever if the page took the message.
    assert!(unsafe { PeekMessageW(&mut message, None, WM_QUIT, WM_QUIT, PM_REMOVE) }.as_bool());
    assert_eq!(message.wParam.0, 37);
}

/// The person's mouse on the page, as the window hands it over.
fn touch(w: &World, page: PageId, does: Does, at: (i32, i32)) {
    let held = [matches!(does, Does::Down(Button::Left)), false, false];
    w.pages.mouse(page, Mouse { does, at, held, ctrl: false, shift: false });
}

#[test]
fn a_line_ahead_of_the_person_asks_for_nothing_and_is_the_one_they_use() {
    use std::io::{BufRead, BufReader, Write};
    use std::sync::{Arc, Mutex};
    // What became of a line on which nothing was asked, when the engine shut it.
    const SHUT: &str = "shut";
    let (_data, w) = world();
    w.open_as(Profile::Mine, "/count");
    // In its first seconds the engine reads which certificates count, once or twice, and each time shuts every line that nobody
    // uses. Where that came in between there was no line to use, and it says nothing of the one that came then.
    let (mut shut_all, ends) = (0, std::time::Instant::now() + Duration::from_secs(20));
    let mut hosts = ["shop.localhost", "127.0.0.1"].into_iter().peekable();
    while let Some(host) = hosts.peek() {
        let listens = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let site = format!("http://{host}:{}", listens.local_addr().expect("an address").port());
        // Each line, with the first thing that was asked on it.
        let lines = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
        let all = lines.clone();
        std::thread::spawn(move || {
            for mut stream in listens.incoming().flatten() {
                let (all, mut first) = (all.clone(), String::new());
                let which = all.lock().map(|mut all| (all.push(None), all.len() - 1).1).expect("the list");
                std::thread::spawn(move || {
                    let read = BufReader::new(stream.try_clone().ok()?).read_line(&mut first).unwrap_or(0);
                    let asked = first.split(' ').nth(1).filter(|_| read > 0);
                    all.lock().ok()?[which] = Some(asked.unwrap_or(SHUT).into());
                    asked?;
                    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").ok()
                });
            }
        });
        let shut = |it: &Option<String>| it.as_deref() == Some(SHUT);
        w.pages.near(&site);
        w.until("a line", || !lines.lock().unwrap().is_empty());
        w.wait(Duration::from_millis(700));
        let before = lines.lock().unwrap().clone();
        assert!(before.iter().all(|it| it.is_none() || shut(it)), "{host}: nothing is asked: {before:?}");
        let page = w.pages.open(Profile::Mine, &format!("{site}/there"));
        w.until("the page", || w.heard(page, |news| matches!(news, News::Loaded { .. })));
        w.pages.close(page);
        let lines = lines.lock().unwrap().clone();
        if lines[..before.len()].iter().all(shut) {
            shut_all += 1;
            assert!(std::time::Instant::now() < ends, "{host}: no line ahead stays, {shut_all} times: {lines:?}");
            continue;
        }
        let came = lines.iter().position(|it| it.as_deref() == Some("/there"));
        assert!(came.is_some_and(|at| at < before.len()), "{host}: it came on a new line: {lines:?}");
        hosts.next();
    }
}

/// All that the engine did on the net, when it has ended.
fn net_list(net: &std::path::Path) -> String {
    let end = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        let list = std::fs::read_to_string(net).unwrap_or_default();
        if list.trim_end().ends_with("]\n}") {
            return list;
        }
        assert!(std::time::Instant::now() < end, "the engine never ended its list");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The engine keeps a list of all that it does on the net, and the person's place keeps where they were.
#[test]
fn a_site_that_only_got_a_line_is_asked_for_nothing_and_written_down_nowhere() {
    fn holds(folder: &std::path::Path, name: &str) -> Vec<String> {
        let wide: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut found = vec![];
        for it in std::fs::read_dir(folder).expect("the place").flatten() {
            if it.path().is_dir() {
                found.extend(holds(&it.path(), name));
            } else if let Ok(all) = std::fs::read(it.path())
                && [name.as_bytes(), &wide].iter().any(|name| all.windows(name.len()).any(|some| some == *name))
            {
                found.push(it.path().display().to_string());
            }
        }
        found
    }
    let data = tempfile::tempdir().expect("a folder");
    let (net, place) = (data.path().join("net.json"), data.path().join("place"));
    // SAFETY: each test runs in a program of its own.
    unsafe { std::env::set_var("NOVA_PAGES_NET", &net) };
    let w = World::new(&place);
    let port = w.site.at("").rsplit(':').next().expect("a port").trim_matches('/').to_owned();
    w.open_as(Profile::Mine, "/count");
    for site in [&format!("http://thought.localhost:{port}"), "https://thought.made-up.test"] {
        w.pages.near(site);
        w.wait(Duration::from_secs(1));
    }
    let page = w.pages.open(Profile::Mine, &format!("http://visited.localhost:{port}/count"));
    w.until("the page", || w.heard(page, |news| *news == News::Loaded { ok: true }));
    // The engine writes down where one was after ten.
    w.wait(Duration::from_secs(12));
    drop(w);
    let list = net_list(&net);
    let asked = |name: &str| list.lines().filter(|it| it.contains(name) && it.contains("\"method\":")).count();
    let told = |name: &str| list.lines().filter(|it| it.contains(name)).count();
    assert!(asked("//visited.localhost") > 0 && !holds(&place, "visited.localhost").is_empty(), "it can be seen");
    for name in ["thought.localhost", "thought.made-up.test"] {
        assert!(told(name) > 0, "{name}: a line");
        assert_eq!(asked(name), 0, "{name}");
        assert_eq!(holds(&place, name), Vec::<String>::new());
    }
}

/// Looking up a name tells it to others, and the name alone can carry words. The engine keeps a list of all it does on the
/// net. Neither name can exist, and both are led to this computer before anybody is asked.
#[test]
fn a_small_page_looks_up_no_name() {
    let data = tempfile::tempdir().expect("a folder");
    let net = data.path().join("net.json");
    let leads = "MAP shut-in.invalid shut-in.localhost, MAP let-out.invalid let-out.localhost";
    // SAFETY: each test runs in a program of its own.
    unsafe {
        std::env::set_var("NOVA_PAGES_NET", &net);
        std::env::set_var("NOVA_PAGES_SWITCHES", format!("--host-resolver-rules=\"{leads}\""));
    }
    // A Nova before this one left the place there, with nothing switched off.
    let old = data.path().join("place/EBWebView/WV2Profile_shut");
    std::fs::create_dir_all(&old).expect("a folder");
    std::fs::write(old.join("Preferences"), "{}").expect("written");
    let w = World::new(&data.path().join("place"));
    let page = |name: &str| {
        format!(
            "<body><link rel=dns-prefetch href='http://{name}.invalid'><link rel=preconnect href='http://{name}.invalid'>x"
        )
    };
    let shut = w.pages.open(ACCOUNT, &shut_in(&page("shut-in"), "", &[], 640).expect("it is short"));
    w.until("the small page", || w.heard(shut, |news| *news == News::Loaded { ok: true }));
    let open = w.pages.open(ACCOUNT, &format!("data:text/html,{}", page("let-out")));
    w.until("the other", || w.heard(open, |news| *news == News::Loaded { ok: true }));
    // The first line of the list says with which words the engine was started.
    let told = |list: &str, name: &str| {
        list.lines().filter(|it| it.contains(name) && !it.contains("host-resolver-rules")).count()
    };
    // A busy computer gets to a name only after seconds. The engine writes its list down in pieces, the last at its end, so
    // that nothing is there yet is no fault here.
    w.wait(Duration::from_secs(2));
    let end = std::time::Instant::now() + Duration::from_secs(30);
    let so_far = || String::from_utf8_lossy(&std::fs::read(&net).unwrap_or_default()).into_owned();
    while told(&so_far(), "let-out.localhost") == 0 && std::time::Instant::now() < end {
        w.wait(Duration::from_millis(200));
    }
    drop(w);
    let list = net_list(&net);
    assert!(told(&list, "let-out.localhost") > 0, "it can be seen");
    assert_eq!(told(&list, "shut-in.localhost"), 0);
}

/// Its script runs as soon as the pointer is over it, and somebody may be writing in the box.
#[test]
fn a_small_page_has_the_keys_only_by_a_press() {
    let (_data, w) = world();
    let room = Room::new(w.window);
    let html = "<body style='margin:0;height:300px'><input autofocus>
        <button style='position:fixed;left:0;top:100px;width:200px;height:80px' onclick=\"nova.say('pressed')\">Say</button>
        <script>setInterval(() => { window.focus(); document.querySelector('input').focus() }, 30)</script>";
    // SAFETY: both ask of this thread's own window.
    let window_has = || unsafe { GetFocus() } == w.window;
    unsafe { SetFocus(Some(w.window)) }.expect("the window writes");
    let page = w.pages.open(ACCOUNT, &shut_in(html, "", &[], 640).expect("it is short"));
    w.pages.place(page, room.place([0, 0, 640, 300], 1.0, false));
    w.until("the small page", || shut::last(&w, page).is_some_and(|it| it.high == 300.0));
    w.wait(Duration::from_secs(2));
    assert!(window_has() && !w.heard(page, |n| *n == News::Focus(true)), "nobody pressed");
    assert_eq!(shut::last(&w, page).expect("it said").said, (0, String::new()));
    // The press that was quicker than the page.
    w.pages.press(page, (40.0, 140.0));
    w.until("its press", || shut::last(&w, page).is_some_and(|it| it.said.1 == "pressed"));
    assert!(w.heard(page, |n| *n == News::Focus(true)));
    w.pages.keyboard(Some(page));
    w.until("the keys go there", || !window_has());
    // One writes in the window again, and its script still wants them.
    w.pages.keyboard(None);
    w.clear();
    w.wait(Duration::from_secs(1));
    assert!(window_has() && !w.heard(page, |n| *n == News::Focus(true)), "they stay in the window");
}

/// A site can leave a program here that answers for it, and that may ask the site for more.
#[test]
fn a_line_wakes_nothing_that_the_site_left_here() {
    use std::io::{BufRead, BufReader, Write};
    use std::sync::{Arc, Mutex};
    let (_data, w) = world();
    let listens = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let site = format!("http://shop.localhost:{}", listens.local_addr().expect("an address").port());
    let asked = Arc::new(Mutex::new(Vec::<String>::new()));
    let all = asked.clone();
    std::thread::spawn(move || {
        for mut stream in listens.incoming().flatten() {
            let all = all.clone();
            std::thread::spawn(move || {
                let mut first = String::new();
                BufReader::new(stream.try_clone().ok()?).read_line(&mut first).ok()?;
                let path = first.split(' ').nth(1)?.to_owned();
                let (kind, words) = match &*path {
                    "/left.js" => ("text/javascript", "onfetch = e => e.respondWith(fetch('/by-it'))"),
                    _ => (
                        "text/html",
                        "<script>navigator.serviceWorker.register('/left.js').then(() => navigator.serviceWorker.ready).then(() => document.title = 'left')</script>",
                    ),
                };
                all.lock().ok()?.push(path);
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{words}",
                    words.len()
                )
                .ok()
            });
        }
    });
    let page = w.pages.open(Profile::Mine, &site);
    w.until("what it leaves", || w.heard(page, |news| matches!(news, News::Title(it) if it == "left")));
    w.pages.close(page);
    w.wait(Duration::from_millis(500));
    asked.lock().unwrap().clear();
    w.pages.near(&site);
    w.wait(Duration::from_secs(2));
    assert_eq!(*asked.lock().unwrap(), Vec::<String>::new());
    let page = w.pages.open(Profile::Mine, &site);
    w.until("the page", || w.heard(page, |news| matches!(news, News::Loaded { .. })));
    assert!(
        asked.lock().unwrap().iter().any(|it| it == "/by-it"),
        "it answers for the site: {:?}",
        asked.lock().unwrap()
    );
}

/// As on a Windows 10 that never got it. It said that the system cannot find the file specified.
#[test]
fn without_the_engine_of_windows_a_page_says_what_is_missing() {
    let (data, w) = world();
    // SAFETY: each test is a program of its own, and the engine has not begun.
    unsafe { std::env::set_var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", data.path()) };
    let page = w.pages.open(ACCOUNT, &w.site.at("/me"));
    w.until("why not", || {
        w.heard(page, |n| matches!(n, News::Failed(why) if why.contains("WebView2") && why.contains("free at")))
    });
}

/// Only here: the engine of a Mac has no security keys for a program that is not a browser, for nobody.
#[test]
fn a_security_key_is_for_the_person() {
    let (_data, w) = world();
    let page = w.open_as(ACCOUNT, "/key");
    assert_eq!(w.run(page, r#"press("Use a key"); pause(2)"#).end, End::YourTurn);
    assert!(w.heard(page, |n| matches!(n, News::YourTurn { reason: Turn::Key, .. })));
}

#[test]
fn the_persons_press_takes_the_page_and_stops_the_program_at_once() {
    let (_data, w) = world();
    let page = w.open("/counts");
    let presses = || w.news.borrow().iter().filter(|(_, news)| matches!(news, News::Title(_))).count();
    let mut slowest = std::time::Duration::ZERO;
    for turn in 0..10 {
        let before = presses();
        let answer = w.start(page, slow_program(), std::time::Duration::from_secs(15));
        let agent = Holder::Agent(w.agent);
        w.until("its first press", || presses() > before);
        // Each time at another moment of its steps.
        w.wait(std::time::Duration::from_millis(turn * 7));
        assert_eq!(w.pages.holder(page), agent);
        // Passing over the page takes nothing.
        touch(&w, page, Does::Move, (300, 300));
        assert_eq!(w.pages.holder(page), agent);
        let pressed = std::time::Instant::now();
        touch(&w, page, Does::Down(Button::Left), (300, 300));
        touch(&w, page, Does::Up(Button::Left), (300, 300));
        w.until("the end", || answer.borrow().is_some());
        let (at, answer) = answer.take().expect("an answer");
        slowest = slowest.max(at - pressed);
        assert_eq!((answer.end, w.pages.holder(page)), (End::Taken, Holder::Person));
        assert!(
            answer.text.starts_with("began") && answer.text.contains("the person took the page"),
            "{}",
            answer.text
        );

        // Nothing comes after it, and nothing may start until the page is given back.
        let refused = w.run(page, "press('Add')");
        assert_eq!(refused.end, End::Taken);
        assert!(refused.text.contains("give it back"), "{}", refused.text);
        w.pages.give_back(page);
        let count = w.does(page, "return read('css=#n')");
        assert!(count.parse::<u32>().expect("a count") > 0);
        w.wait(std::time::Duration::from_millis(100));
        assert_eq!(w.does(page, "return read('css=#n')"), count, "the old program still presses");
    }
    println!("slowest of 10: {slowest:?}");
    assert!(slowest < std::time::Duration::from_millis(50), "{slowest:?}");
}

/// Where the middle of a thing is, in real pixels, as the page says it.
/// An agent that was stopped in the middle of its typing leaves the keyboard to the person.
#[test]
fn after_the_persons_press_their_letters_go_where_they_want() {
    let (_data, w) = world();
    let page = w.open("/steals?input-a");
    let at = w.does(page, r#"look(); return read("css=#at")"#);
    let at: Vec<f64> = at.split(' ').map(|n| n.parse().expect("a number")).collect();
    let at = (at[0] as i32, at[1] as i32);
    let words = "abcdefghi ".repeat(20);
    let typing = Want::Run { program: format!(r#"say("began"); type("Note", "{words}")"#), folder: None };
    let answer = w.start(page, typing, Duration::from_secs(15));
    w.until("the first letters", || w.heard(page, |n| matches!(n, News::Title(t) if t == "5 letters")));
    touch(&w, page, Does::Down(Button::Left), at);
    touch(&w, page, Does::Up(Button::Left), at);
    w.until("the end", || answer.borrow().is_some());
    assert_eq!(answer.take().expect("an answer").1.end, End::Taken);
    // A hand needs longer from the mouse to the keys.
    w.wait(Duration::from_millis(350));
    w.pages.key(page, "End");
    w.pages.types(page, "m");
    w.pages.types(page, "ine");
    w.wait(Duration::from_millis(200));
    w.pages.give_back(page);
    assert_eq!(w.does(page, r#"return read("css=#o")"#), "keptmine");
    let note = w.does(page, r#"return read("css=#a")"#);
    assert!(!note.is_empty() && note.len() < words.len(), "it was in the middle of it: {note}");
}

fn middle(w: &World, page: PageId, scale: f64) -> (i32, i32) {
    let picture = w.run(page, "say(look())");
    assert_eq!(picture.end, End::Done);
    let at = w.does(page, "return read('css=#at')");
    let (x, y) = at.split_once(' ').expect("two numbers");
    let real = |n: &str| (n.parse::<f64>().expect("a number") * scale) as i32;
    (real(x), real(y))
}

/// A hand that pulls the edge beside a page tells its engine where it lies now, up to 144 times a second, and nothing else.
#[cfg(debug_assertions)]
#[test]
fn a_page_that_gets_wider_is_told_only_that() {
    let (_data, w) = world();
    let (room, page) = (Room::new(w.window), w.open("/paces"));
    let place = |wide, scale| w.pages.place(page, room.place([0, 0, wide, 500], scale, false));
    // It says every size that it had since the last press.
    let size = |is: &str| {
        w.does(page, r#"press("Say")"#);
        w.does(page, "return read('css=#out')").ends_with(&format!(",{is}"))
    };
    place(700, 1.0);
    w.until("its first size", || size("700,500"));
    let before = TOLD.get();
    (0..40).for_each(|n| place(701 + n, 1.0));
    // Before it is asked: an agent's question wakes it, which is told too.
    assert_eq!(TOLD.get() - before, 0, "for forty movements of a hand");
    w.until("its last size", || size("740,500"));
    place(740, 2.0);
    w.until("points twice as large", || size("370,250"));
    w.pages.place(page, None);
    place(740, 1.0);
    w.until("in sight again", || size("740,500"));
}

/// The page in a window at 100% and 150%, at its own size and zoomed, and as a small picture of itself: the person and
/// the agent both hit the same button.
#[test]
fn person_and_agent_hit_the_same_button_at_every_size() {
    let (_data, w) = world();
    let room = Room::new(w.window);
    let page = w.open("/spot");
    let mut count = 0;
    for (scale, zoom, small) in
        [(1.0, 1.0, false), (1.5, 1.0, false), (1.0, 1.5, false), (1.5, 0.8, false), (1.0, 1.0, true)]
    {
        let here = format!("scale {scale}, zoom {zoom}, small {small}");
        w.pages.place(page, room.place([40, 60, 700, 500], scale, small));
        w.pages.zoom(page, zoom);
        w.wait(std::time::Duration::from_millis(300));
        w.does(page, r#"press("Add")"#);
        count += 1;
        assert_eq!(w.does(page, "return read('css=#n')"), count.to_string(), "the agent, {here}");
        let shrink = if small { (700.0f64 / 1280.0).min(500.0 / 800.0) } else { 1.0 };
        let at = middle(&w, page, scale * zoom * shrink);
        w.pages.leave(page, w.agent);
        touch(&w, page, Does::Move, at);
        touch(&w, page, Does::Down(Button::Left), at);
        touch(&w, page, Does::Up(Button::Left), at);
        assert_eq!(w.pages.holder(page), Holder::Nobody, "with no agent there is nothing to take");
        w.wait(std::time::Duration::from_millis(200));
        count += 1;
        assert_eq!(w.does(page, "return read('css=#n')"), count.to_string(), "the person, {here}");
        w.pages.leave(page, w.agent);
    }
}

/// Whoever reads along moves the page with their own wheel. It stays the agent's, which does not pull it away under
/// their hand and goes on where it was.
#[test]
fn the_persons_wheel_moves_an_agents_page_and_takes_nothing() {
    let (_data, w) = world();
    let page = w.open("/rolls");
    let stands = || -> Vec<i32> {
        let all = w.news.borrow();
        let titles =
            all.iter().filter_map(|(_, n)| if let News::Title(it) = n { it.strip_prefix("at ") } else { None });
        titles.filter_map(|it| it.parse().ok()).collect()
    };
    let program = r#"for (let n = 0; n < 10; n++) press("Add"); return read("css=#n")"#;
    let answer = w.start(page, Want::Run { program: program.into(), folder: None }, Duration::from_secs(40));
    let agent = Holder::Agent(w.agent);
    w.wait(Duration::from_millis(500));
    let before = stands().len();
    for _ in 0..12 {
        touch(&w, page, Does::Wheel(-120), (300, 300));
        w.wait(Duration::from_millis(100));
    }
    w.until("the page to move", || stands().len() > before && stands().last().is_some_and(|at| *at > 600));
    assert_eq!((w.pages.holder(page), answer.borrow().is_some()), (agent, false));
    let went = stands().split_off(before);
    assert!(went.is_sorted(), "{went:?}");
    // Each of these comes just when the hand aims again. What moved away meanwhile is pressed after that, and once.
    for _ in 0..8 {
        touch(&w, page, Does::Wheel(-120), (300, 300));
        w.wait(Duration::from_millis(900));
    }
    w.until("the agent goes on", || answer.borrow().is_some());
    let (_, answer) = answer.take().expect("an answer");
    assert_eq!(answer.end, End::Done, "{}", answer.text);
    let back = stands().split_off(before + went.len()).into_iter().min();
    assert!(back.is_some_and(|at| at < 200), "what it presses stands at the top, so it goes back there: {back:?}");
    assert!(answer.text.ends_with("10"), "each press once: {}", answer.text);
}

/// The engine shows no question of its own in such a window, and a page would wait for ever.
#[test]
fn a_site_asks_the_person_for_what_only_they_can_give() {
    let (_data, w) = world();
    let wishes = |page| {
        let all = w.news.borrow();
        all.iter()
            .filter_map(|(id, n)| if let (News::Wishes(it), true) = (n, *id == page) { Some(it.clone()) } else { None })
            .collect::<Vec<_>>()
    };
    let titled = |page, title: &str| w.until(title, || w.heard(page, |n| *n == News::Title(title.into())));
    let opens = || {
        let page = w.open_as(Profile::Mine, "/wants");
        w.pages.watch(page, Some(Watch { wide: 400, high: 300, every: Duration::from_secs(1) }));
        titled(page, "here");
        // The engine takes no key before a page has painted, and nobody presses one before they see it.
        let here = w.news.borrow().len();
        w.until("a picture of it", || {
            w.news.borrow()[here..].iter().any(|(id, n)| *id == page && matches!(n, News::Seen { .. }))
        });
        page
    };
    let press = |page, keys: &[&str]| keys.iter().for_each(|key| w.pages.key(page, key));
    let wish = |what| Some(Wish { origin: format!("http://127.0.0.1:{}", w.site.port), what });

    let page = opens();
    press(page, &["Enter"]);
    w.until("the question", || wishes(page) == [wish(May::Place)]);
    w.pages.allow(page, false);
    titled(page, "place 1 1");
    // It asks again at once, and the person is not asked again.
    press(page, &["Enter"]);
    titled(page, "place 1 2");
    assert_eq!(wishes(page), [wish(May::Place), None]);
    press(page, &["Tab", "Enter"]);
    w.until("the other question", || wishes(page).len() == 3);
    w.pages.allow(page, true);
    titled(page, "notices granted granted 3");
    assert_eq!(wishes(page)[2..], [wish(May::Notify), None]);
    // A yes holds for the site, and the no was for that page.
    let other = opens();
    press(other, &["Tab", "Enter"]);
    titled(other, "notices granted granted 1");
    press(other, &["Shift+Tab", "Enter"]);
    w.until("the question", || wishes(other) == [wish(May::Place)]);
    // Who goes on leaves no question behind.
    w.pages.go(other, &w.site.at("/one"));
    w.until("the end of it", || wishes(other).last() == Some(&None));
    // An agent takes the page: the person is not there to answer any more.
    let taken = opens();
    press(taken, &["Enter"]);
    w.until("the question", || wishes(taken) == [wish(May::Place)]);
    w.does(taken, "1");
    titled(taken, "place 1 1");
    assert_eq!(wishes(taken), [wish(May::Place), None]);
    // An agent gets a no, and nobody hears of it.
    let its = w.open("/wants");
    w.does(its, r#"press("Notices")"#);
    titled(its, "notices denied default 1");
    assert!(wishes(its).is_empty());
}

/// Who listens or looks is told, and ends when the yes is taken back. The microphone and the camera are made up by the
/// engine, which is looked at before anybody says yes: none of this computer is opened.
#[test]
fn what_listens_is_told_and_ends_when_its_yes_is_taken_back() {
    // SAFETY: this test has its process for itself, and no other thread runs yet.
    unsafe { std::env::set_var("NOVA_PAGES_MADE_UP", "1") };
    let (_data, w) = world();
    let titled = |page, title: &str| w.until(title, || w.heard(page, |n| *n == News::Title(title.into())));
    let opens = |path: &str| {
        let page = w.open_as(Profile::Mine, path);
        w.pages.watch(page, Some(Watch { wide: 400, high: 300, every: Duration::from_secs(1) }));
        page
    };
    let wants = |page, what: &str| w.pages.go(page, &w.site.at(&format!("/hears#{what}")));
    let asked = |page| {
        let all = w.news.borrow();
        all.iter().filter(|(id, n)| *id == page && matches!(n, News::Wishes(Some(_)))).count()
    };
    let listens = |page| {
        w.news.borrow().iter().rev().find_map(|(id, n)| match n {
            News::Listens(it) if *id == page => Some(it.clone()),
            _ => None,
        })
    };
    let site = format!("http://127.0.0.1:{}", w.site.port);
    let (hears, sees) = ((site.clone(), May::Hear), (site.clone(), May::See));

    // From outside: which documents have it, as they say it themselves.
    let has = |what: &str| {
        w.wait(Duration::from_millis(500));
        let from = w.site.asked().len();
        w.wait(Duration::from_secs(1));
        let all = w.site.asked().split_off(from);
        let all = all.iter().filter(|it| it.contains(&format!("/has-{what}-")) && it.contains("-live"));
        all.collect::<std::collections::HashSet<_>>().len()
    };

    let one = opens("/hears");
    assert!(w.engine_says("--use-fake-device-for-media-stream"), "or it would open the real ones");
    wants(one, "audio");
    w.until("the question", || asked(one) == 1);
    assert_eq!(listens(one), None, "not before I said yes");
    w.pages.allow(one, true);
    titled(one, "made up audio");
    wants(one, "video");
    w.until("the other question", || asked(one) == 2);
    w.pages.allow(one, true);
    titled(one, "made up video");
    assert_eq!(listens(one), Some(vec![hears.clone(), sees.clone()]));
    // Another page of the site needs no question, and is told all the same.
    let two = opens("/hears#audio");
    titled(two, "made up audio");
    assert!(asked(two) == 0 && listens(two) == Some(vec![hears.clone()]));
    assert_eq!((has("audio"), has("video")), (2, 1));

    w.pages.lets(&site, May::Hear, false);
    w.until("the question of the one that wants it still", || asked(two) == 1);
    w.until("the camera, which it still may", || listens(one) == Some(vec![sees.clone()]));
    assert_eq!(
        (listens(two), has("audio"), has("video")),
        (Some(vec![]), 0, 1),
        "nobody hears me, whatever the page does"
    );
    // It can have it back without a question.
    w.pages.allow(two, false);
    w.pages.lets(&site, May::Hear, true);
    w.pages.reload(two);
    w.until("the microphone", || listens(two) == Some(vec![hears.clone()]));
    assert_eq!(asked(two), 1);
    // Who leaves does not listen any more.
    w.pages.go(two, &w.site.at("/one"));
    w.until("the end of it", || listens(two) == Some(vec![]));

    // A page may hand it on to a frame of another site. That counts as the page's own, and ends with it.
    let page = opens("/calls");
    w.until("the frame", || listens(page) == Some(vec![hears.clone()]));
    assert_eq!((asked(page), has("audio")), (0, 1));
    w.pages.lets(&site, May::Hear, false);
    w.until("the question", || asked(page) == 1);
    assert_eq!((listens(page), has("audio")), (Some(vec![]), 0));

    // A page that an agent opened has none while nobody looks. Before the person it asks, and that yes is for it alone.
    w.pages.lets(&site, May::Hear, true);
    let room = Room::new(w.window);
    let theirs = w.open("/hears#audio");
    titled(theirs, "NotAllowedError");
    assert_eq!(asked(theirs), 0);
    w.pages.place(theirs, room.place([0, 0, 700, 500], 1.0, false));
    w.pages.reload(theirs);
    w.until("its question", || asked(theirs) == 1);
    w.pages.allow(theirs, true);
    titled(theirs, "made up audio");
    let next = w.open("/hears#audio");
    titled(next, "NotAllowedError");
    assert_eq!((asked(next), listens(next)), (0, None));
}

/// Which page is heard is told, and one press silences it. It plays on.
#[test]
fn a_page_says_that_it_is_heard_and_can_be_silenced() {
    let (_data, w) = world();
    let page = w.open("/sounds");
    let last = || {
        w.news.borrow().iter().rev().find_map(|(id, n)| match n {
            News::Sound { plays, silent } if *id == page => Some((*plays, *silent)),
            _ => None,
        })
    };
    assert_eq!(last(), None, "a page without a sound says nothing of it");
    w.pages.silence(page, true);
    w.until("the word that it is silent", || last() == Some((false, true)));
    w.does(page, r#"press("Play")"#);
    w.until("the sound", || last() == Some((true, true)));
    w.pages.silence(page, false);
    w.until("the word that it is heard", || last() == Some((true, false)));
    w.does(page, r#"press("End")"#);
    w.until("the end", || last() == Some((false, false)));
}

#[test]
fn many_sleeping_pages_are_put_away_and_come_back_as_they_were() {
    let (_data, w) = world();
    w.pages.has_memory(world::full);
    let kept = w.open("/words");
    let go = format!(r#"goto("{}"); scroll("down"); scroll("down"); return read("css=#out")"#, w.site.at("/keeps"));
    let who = w.does(kept, &go);
    // One that an agent has stays awake.
    w.pages.leave(kept, w.agent);
    let typed = w.open("/count");
    w.does(typed, r#"type("Note", "do not lose this")"#);
    w.pages.leave(typed, w.agent);
    let others: Vec<_> = (0..5).map(|_| w.open("/me")).collect();
    let asleep = |id| w.heard(id, |n| *n == News::Asleep(true));
    // Each controller answers TrySuspend separately, even when all seven timers rang together.
    for id in [kept, typed].iter().chain(&others) {
        w.until("this page to sleep", || asleep(*id));
    }
    assert!([kept, typed].iter().chain(&others).all(|id| asleep(*id)));
    assert!(w.pages.loses_nothing(kept) && others.iter().all(|id| w.pages.loses_nothing(*id)));
    assert!(!w.pages.loses_nothing(typed), "words that were not sent");
    let loads = |id| w.news.borrow().iter().filter(|(p, n)| *p == id && matches!(n, News::Loaded { .. })).count();
    let (was, was_typed) = (loads(kept), loads(typed));
    assert_eq!(w.does(typed, r#"return read("Note")"#), "do not lose this");
    assert_eq!(loads(typed), was_typed, "it was never put away");
    assert_eq!(w.does(kept, r#"return read("css=#out")"#), who, "what the site keeps for this page");
    assert_eq!(loads(kept), was + 1, "it was put away and loaded again");
    let look = w.look(kept, false);
    assert!(look.contains("In sight: 1280 to 2080"), "{look}");
    w.does(kept, "back(); waitFor('Red fish')");
}

/// With memory enough for all, so that nothing else ends its program.
#[test]
fn a_page_whose_tab_went_by_itself_ends_its_program_and_keeps_its_way_back() {
    let (_data, w) = world();
    w.pages.has_memory(world::roomy);
    let page = w.open_as(Profile::Mine, "/words");
    w.pages.go(page, &w.site.at("/keeps"));
    w.until("the second one", || w.heard(page, |n| matches!(n, News::CanGo { back: true, .. })));
    w.pages.put_away(page);
    assert!(!w.pages.loses_nothing(page), "it is awake");
    w.until("its sleep", || w.heard(page, |n| *n == News::Asleep(true)));
    w.pages.put_away(page);
    // It was the only page, so with it goes all of the engine.
    w.until("the end of its program", || w.engine_processes().is_empty());
    w.clear();
    let room = Room::new(w.window);
    w.pages.place(page, room.place([0, 0, 700, 500], 1.0, false));
    w.until("the page to load", || w.heard(page, |n| matches!(n, News::Loaded { ok: true })));
    w.pages.back(page);
    w.until("the one before", || w.heard(page, |n| *n == News::Title("/words".into())));
}

/// With each that falls asleep there is one too many, and the engine's word of it is what puts another away.
#[test]
fn tabs_that_put_each_other_away_as_they_fall_asleep_all_come_back() {
    let (_data, w) = world();
    w.pages.has_memory(world::full);
    let pages: Vec<_> = (0..14).map(|_| w.open("/me")).collect();
    for _ in 0..2 {
        for page in &pages {
            w.until("its sleep", || w.heard(*page, |n| *n == News::Asleep(true)));
        }
        w.wait(Duration::from_secs(1));
        w.clear();
        for page in &pages {
            assert_eq!(w.does(*page, r#"return read("css=#who")"#), "nobody");
            // One that an agent has stays awake.
            w.pages.leave(*page, w.agent);
        }
    }
}

/// It typed there and thinks, or works elsewhere, when the program of the page ends.
#[test]
fn an_agent_hears_that_what_it_typed_is_gone_with_the_program_of_the_page() {
    let (_data, w) = world();
    let page = w.open("/count");
    w.does(page, r#"type("Note", "kept nowhere")"#);
    w.news.borrow_mut().clear();
    w.crash(page);
    w.until("its return", || w.heard(page, |n| *n == News::Loaded { ok: true }));
    assert!(w.does(page, r#"return read("Note")"#).contains("What you did on it is gone"));
    assert_eq!(w.does(page, r#"return read("Note")"#), "", "once is enough");
    // Where it only read nothing is gone.
    w.news.borrow_mut().clear();
    w.crash(page);
    w.until("its return", || w.heard(page, |n| *n == News::Loaded { ok: true }));
    assert_eq!(w.does(page, r#"return read("Note")"#), "");
}

#[test]
fn a_page_that_dies_comes_back() {
    let (_data, w) = world();
    let page = w.open_as(Profile::Mine, "/count");
    let deaths = |b| w.news.borrow().iter().filter(|(_, n)| matches!(n, News::Died { back, .. } if *back == b)).count();
    let loads = || w.news.borrow().iter().filter(|(_, n)| *n == News::Loaded { ok: true }).count();
    for time in 1..=2 {
        let answer = w.start(page, slow_program(), std::time::Duration::from_secs(15));
        w.wait(std::time::Duration::from_millis(200));
        let before = loads();
        w.crash(page);
        w.until("its death", || deaths(true) == time);
        assert_eq!(answer.take().expect("an answer").1.end, End::Gone);
        w.until("its return", || loads() > before);
        assert_eq!(w.does(page, r#"press("Add"); return read("css=#n")"#), "1");
        // Nova's corner is there again from the start of the page.
        assert_eq!(w.does(page, r#"type("Note", "x"); return read("Note")"#), "x");
    }
    // One that keeps dying stays down until the person loads it.
    w.crash(page);
    w.until("the last death", || deaths(false) == 1);
    w.wait(std::time::Duration::from_millis(300));
    let before = loads();
    w.pages.reload(page);
    w.until("its return", || loads() > before);
}

#[test]
fn all_pages_come_back_when_the_engine_dies() {
    let (_data, w) = world();
    let pages = [w.open_as(Profile::Mine, "/count"), w.open("/me")];
    for id in w.engine_processes() {
        World::kill(id);
    }
    for page in pages {
        w.until("its return", || {
            let news = w.news.borrow();
            let died = news.iter().position(|(id, n)| *id == page && matches!(n, News::Died { back: true, .. }));
            died.is_some_and(|at| news[at..].iter().any(|(id, n)| *id == page && *n == News::Loaded { ok: true }))
        });
    }
    assert_eq!(w.does(pages[0], r#"press("Add"); return read("css=#n")"#), "1");
    assert_eq!(w.does(pages[1], r#"return read("css=#who")"#), "nobody");
}

/// The Mac has its own of this. The engine refuses much that a page is told while it sleeps, and nobody may miss that something was forgotten.
#[test]
fn a_page_that_sleeps_does_what_it_is_told() {
    let (_data, w) = world();
    w.pages.has_memory(crate::world::roomy);
    // The last two it has at hand, and those stay awake.
    let pages: Vec<_> = (0..7).map(|_| w.open("/count")).collect();
    let [goes, reloads, afresh, later, stops, ..] = pages[..] else { unreachable!() };
    pages.iter().for_each(|page| _ = w.does(*page, r#"press("Add")"#));
    pages[..5].iter().for_each(|page| sleeps(&w, *page));
    w.clear();
    w.pages.stop(stops);
    w.pages.zoom(later, 1.5);
    w.pages.silence(later, true);
    w.pages.go(goes, &w.site.at("/count"));
    w.pages.reload(reloads);
    w.pages.afresh(afresh);
    for (page, what) in [(goes, "going"), (reloads, "loading again"), (afresh, "loading afresh")] {
        w.until(what, || w.heard(page, |n| matches!(n, News::Loaded { ok: true })));
        assert_eq!(w.does(page, r#"return read("css=#n")"#), "0", "{what}");
    }
    w.until("its silence", || w.heard(later, |n| *n == News::Sound { plays: false, silent: true }));
    for page in [later, stops] {
        assert!(!w.heard(page, |n| matches!(n, News::Loading)), "it stays as it was");
        assert_eq!(w.does(page, r#"return read("css=#n")"#), "1");
    }
}

#[test]
fn title_address_icon_history_zoom_and_find() {
    let (_data, w) = world();
    let page = w.open_as(Profile::Mine, "/icon");
    let heard = |news: News| w.until(&format!("{news:?}"), || w.heard(page, |n| *n == news));
    heard(News::Title("icon".into()));
    heard(News::Address(w.site.at("/icon")));
    w.until("the icon", || w.heard(page, |n| matches!(n, News::Icon(Some(png)) if png.starts_with(b"\x89PNG"))));
    w.pages.go(page, &w.site.at("/words"));
    heard(News::CanGo { back: true, forward: false });
    heard(News::Title("/words".into()));
    w.pages.zoom(page, 1.25);
    heard(News::Zoom(1.25));
    w.pages.find(page, "fish");
    w.until("three matches", || w.heard(page, |n| matches!(n, News::Found { of: 3, .. })));
    w.pages.find_next(page, false);
    w.until("the second", || w.heard(page, |n| matches!(n, News::Found { at: 2, of: 3 })));
    w.pages.find(page, "");
    w.news.borrow_mut().clear();
    w.pages.back(page);
    heard(News::Title("icon".into()));
    heard(News::CanGo { back: false, forward: true });
    w.pages.forward(page);
    heard(News::Title("/words".into()));
}

/// The same as on a Mac (`tests/mac/flows.rs`): as it is, and what it says is heard in the other window alone.
#[test]
fn a_page_goes_into_another_window_as_it_is() {
    let (data, w) = world();
    let other = World::new(data.path());
    let room = Room::new(w.window);
    // From the site of the other one, which is still there when this one is gone.
    let page = w.pages.open(Profile::Mine, &other.site.at("/count"));
    w.until("the page to load", || w.heard(page, |n| matches!(n, News::Loaded { .. })));
    w.pages.place(page, room.place([0, 0, 700, 500], 1.0, false));
    w.does(page, r#"type("Note", "half a name"); press("Add")"#);
    assert!(!w.pages.hands(page, &other.pages), "an agent has it");
    assert!(w.pages.at(page).is_some());
    w.pages.give_back(page);
    // A search goes along too.
    w.pages.find(page, "Add");
    w.until("a match", || w.heard(page, |n| matches!(n, News::Found { .. })));

    assert!(w.pages.is_free(page) && w.pages.hands(page, &other.pages));
    assert!(w.pages.at(page).is_none() && other.pages.at(page).is_some());
    (w.clear(), other.clear());
    let there = Room::new(other.window);
    other.pages.place(page, there.place([0, 0, 500, 400], 1.0, false));
    let is = r#"return read("Note") + read("css=#n")"#;
    assert_eq!(other.does(page, is), "half a name1");
    other.pages.give_back(page);
    other.pages.find_next(page, false);
    other.until("the match is said there", || other.heard(page, |n| matches!(n, News::Found { .. })));
    assert!(w.news.borrow().iter().all(|it| it.0 != page), "{:?}", w.news.borrow());
    // The first window closes, and the page works on.
    let window = w.window;
    (drop(room), drop(w));
    // SAFETY: a window of this thread, and nothing of ours is in it any more.
    unsafe { windows::Win32::UI::WindowsAndMessaging::DestroyWindow(window) }.expect("its end");
    assert_eq!(other.does(page, is), "half a name1");
    other.pages.give_back(page);
    // Its rest is counted in the new window, and so is the end of the engine.
    other.pages.place(page, None);
    other.until("its sleep", || other.heard(page, |n| *n == News::Asleep(true)));
    other.pages.place(page, there.place([0, 0, 500, 400], 1.0, false));
    other.clear();
    other.engine_processes().into_iter().for_each(World::kill);
    other.until("it comes back", || other.heard(page, |n| matches!(n, News::Loaded { ok: true })));
}

#[test]
fn a_page_out_of_sight_sleeps_and_wakes_where_it_was() {
    let (_data, w) = world();
    let room = Room::new(w.window);
    let page = w.open_as(Profile::Mine, "/count");
    w.pages.place(page, room.place([0, 0, 700, 500], 1.0, false));
    w.does(page, r#"type("Note", "kept")"#);
    w.pages.give_back(page);
    w.pages.place(page, None);
    w.until("its sleep", || w.heard(page, |n| *n == News::Asleep(true)));
    // An agent wakes it, and it is as it was.
    assert_eq!(w.does(page, r#"press("Add"); return read("Note") + read("css=#n")"#), "kept1");
    assert!(w.heard(page, |n| *n == News::Asleep(false)));
}

#[test]
fn a_page_out_of_sight_needs_less_before_it_sleeps_and_all_of_it_when_somebody_is_there() {
    let (_data, w) = world();
    let room = Room::new(w.window);
    let place = || room.place([0, 0, 700, 500], 1.0, false);
    let page = w.open_as(Profile::Mine, "/count");
    w.pages.place(page, place());
    assert_eq!(w.pages.has_less(page), Some(false));
    w.pages.place(page, None);
    // Not in the same moment: it is drawn once more, so that one sees what it was when one comes back.
    w.until("less for it", || w.pages.has_less(page) == Some(true));
    assert!(!w.heard(page, |n| *n == News::Asleep(true)), "long before it sleeps");
    w.pages.place(page, place());
    assert_eq!(w.pages.has_less(page), Some(false));
    // One that somebody watches from elsewhere is not out of sight.
    w.looks(page);
    w.pages.place(page, None);
    assert_eq!(w.pages.has_less(page), Some(false));
    w.pages.watch(page, None);
    w.until("its sleep", || w.heard(page, |n| *n == News::Asleep(true)));
    assert_eq!(w.pages.has_less(page), Some(true));
    w.pages.place(page, place());
    assert_eq!(w.pages.has_less(page), Some(false));
}

#[test]
fn a_page_in_a_window_that_nobody_sees_sleeps_and_is_there_at_once() {
    let (_data, w) = world();
    let room = Room::new(w.window);
    let page = w.open_as(Profile::Mine, "/count");
    w.pages.place(page, room.place([0, 0, 700, 500], 1.0, false));
    w.pages.covered(true);
    w.wait(Duration::from_secs(20));
    assert!(!w.heard(page, |n| *n == News::Asleep(true)), "people look at another window for a moment");
    w.wait(Duration::from_secs(8));
    w.until("its sleep", || w.heard(page, |n| *n == News::Asleep(true)));
    w.news.borrow_mut().clear();
    w.pages.covered(false);
    w.until("its return", || w.heard(page, |n| *n == News::Asleep(false)));
    assert!(!w.heard(page, |n| *n == News::Loading), "as it was");
}

#[test]
fn of_large_pages_out_of_sight_only_the_last_one_stays() {
    let (_data, w) = world();
    w.pages.has_memory(world::roomy);
    let pages: Vec<_> = (0..3).map(|_| w.open_as(ACCOUNT, "/large")).collect();
    for page in &pages {
        w.wait(Duration::from_secs(1));
        w.until("its sleep", || w.heard(*page, |n| *n == News::Asleep(true)));
    }
    // The engine says what each weighs a moment later.
    w.wait(Duration::from_secs(3));
    w.news.borrow_mut().clear();
    let loads = |page| {
        w.look(page, false);
        w.heard(page, |n| *n == News::Loading)
    };
    let again: Vec<_> = pages.iter().map(|page| loads(*page)).collect();
    assert_eq!(again.iter().filter(|it| !**it).count(), 1, "which of them had to load again: {again:?}");
}

/// Somebody leaves a tab for a moment and comes back to it. With little memory free it was thrown out as soon as it slept.
#[test]
fn the_tabs_used_last_are_still_there_on_a_full_computer() {
    let (_data, w) = world();
    w.pages.has_memory(world::full);
    let room = Room::new(w.window);
    let tabs = [(); 5].map(|()| {
        let tab = w.open_as(Profile::Mine, "/large");
        w.pages.place(tab, room.place([0, 0, 700, 500], 1.0, false));
        w.wait(Duration::from_millis(300));
        w.pages.place(tab, None);
        tab
    });
    for tab in tabs {
        w.until("its sleep", || w.heard(tab, |n| *n == News::Asleep(true)));
    }
    // The engine says what each weighs a moment later.
    w.wait(Duration::from_secs(3));
    w.clear();
    let loads = tabs.map(|tab| {
        w.look(tab, false);
        w.heard(tab, |n| *n == News::Loading)
    });
    assert_eq!(loads, [true, true, false, false, false], "which of them had to load again");
}

/// Four tabs of the person that are left shortly after each other, so that each looks at the memory shortly after the one
/// before. In the same moment all would choose the same tab, for here one goes a little after it was chosen. Opened one after
/// the other on a slow computer they do it seconds apart, and the system has enough again.
fn left_shortly_after_each_other(w: &World, room: &Room) -> [PageId; 4] {
    w.pages.has_memory(world::roomy);
    let tabs = [(); 4].map(|()| w.open_as(Profile::Mine, "/me"));
    tabs.iter().for_each(|tab| w.pages.place(*tab, room.place([0, 0, 700, 500], 1.0, false)));
    w.wait(Duration::from_millis(500));
    w.clear();
    for tab in tabs {
        w.pages.place(tab, None);
        w.wait(Duration::from_millis(300));
    }
    for tab in tabs {
        w.until("its sleep", || w.heard(tab, |n| *n == News::Asleep(true)));
    }
    tabs
}

/// Each that sleeps does it every half minute, and `until` waits for less.
fn looks_at_the_memory(w: &World) {
    let end = std::time::Instant::now() + Duration::from_secs(45);
    while world::ran_out().is_none() {
        assert!(std::time::Instant::now() < end, "nobody looked at the memory");
        w.breathe();
    }
}

/// The system needs a moment to say that it has enough again. All but one went within that.
#[test]
fn when_the_system_runs_out_one_tab_goes_before_it_is_asked_again() {
    let (_data, w) = world();
    let tabs = left_shortly_after_each_other(&w, &Room::new(w.window));
    w.pages.has_memory(world::runs_out_for_a_moment);
    looks_at_the_memory(&w);
    w.wait(Duration::from_secs(8));
    w.clear();
    let loads = tabs.map(|tab| {
        w.look(tab, false);
        w.heard(tab, |n| *n == News::Loading)
    });
    assert_eq!(loads.iter().filter(|it| **it).count(), 1, "which of them had to load again: {loads:?}");
}

/// Windows can say no in a bad moment, and then the page stayed awake for as long once more.
#[test]
fn a_page_that_windows_does_not_let_sleep_yet_is_asked_again_shortly_after() {
    let (_data, w) = world();
    let page = w.open("/me");
    SAYS_NO.set(1);
    w.until("its sleep", || w.heard(page, |n| *n == News::Asleep(true)));
    assert_eq!(SAYS_NO.get(), 0, "nothing was in its way");
}

/// Now and then the engine does not say that a page is loaded, though it is whole. Then its sign turned for good, and an
/// agent that opened it waited for that.
#[test]
fn a_page_whose_end_the_engine_does_not_say_is_loaded_all_the_same() {
    let (_data, w) = world();
    LOSES_THE_END.set(1);
    let page = w.open("/me");
    assert_eq!(LOSES_THE_END.get(), 0, "its end was said");
    // The next one says it itself, and neither says it twice.
    w.clear();
    w.pages.go(page, &w.site.at("/count"));
    w.until("the next one", || w.heard(page, |n| matches!(n, News::Loaded { ok: true })));
    w.wait(Duration::from_secs(7));
    let ends = w.news.borrow().iter().filter(|it| matches!(it.1, News::Loaded { .. })).count();
    assert_eq!(ends, 1, "{:?}", w.news.borrow());
}

/// One that has begun and is not whole yet says so only at its end.
#[test]
fn a_page_that_takes_long_is_not_loaded_before_it_is_whole() {
    let (_data, w) = world();
    let from = std::time::Instant::now();
    let page = w.opens(Profile::Mine, &w.site.at("/late-picture"));
    w.until("its end", || w.heard(page, |n| matches!(n, News::Loaded { .. })));
    assert!(from.elapsed() > Duration::from_secs(8), "after {:?}", from.elapsed());
    let said = w.pages.at(page);
    assert!(said.is_some_and(|it| it.ends_with("/late-picture")));
}

/// It was the next one to go, and is the one used last now.
#[test]
fn a_tab_one_comes_back_to_goes_no_more() {
    let (_data, w) = world();
    let room = Room::new(w.window);
    let tabs = left_shortly_after_each_other(&w, &room);
    w.pages.has_memory(world::runs_out);
    looks_at_the_memory(&w);
    w.wait(Duration::from_secs(1));
    let next = tabs[1];
    w.clear();
    let looks = || {
        w.pages.place(next, room.place([0, 0, 700, 500], 1.0, false));
        w.wait(Duration::from_millis(500));
        w.pages.place(next, None);
    };
    looks();
    w.until("its sleep", || w.heard(next, |n| *n == News::Asleep(true)));
    w.wait(Duration::from_secs(12));
    looks();
    assert!(!w.heard(next, |n| *n == News::Loading), "it had to load again");
}

thread_local! { static ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// It has nothing that it could load again, so there is nothing to put away.
#[test]
fn a_page_that_is_kept_ready_sleeps_and_rings_no_more() {
    let (_data, w) = world();
    w.pages.has_memory(|| {
        ASKED.set(ASKED.get() + 1);
        world::roomy()
    });
    w.pages.warm();
    // It rests for fifteen seconds from here on, and how long the engine took to begin is no part of that.
    w.until("the engine", || w.news.borrow().iter().any(|(_, n)| *n == News::Ready));
    w.until("its sleep", || w.news.borrow().iter().any(|(_, n)| *n == News::Asleep(true)));
    // The engine says what it weighs a moment later, and that asks once more.
    w.wait(Duration::from_secs(3));
    let asked = ASKED.get();
    w.wait(Duration::from_secs(32));
    assert_eq!(ASKED.get(), asked, "it looked again whether there is memory for it");
}

/// The agent thinks for longer than a page of nobody would stay awake, and nobody has the page open.
#[test]
fn a_page_in_the_background_runs_at_full_speed_as_long_as_an_agent_has_it() {
    let (_data, w) = world();
    let room = Room::new(w.window);
    let page = w.open("/paces");
    w.pages.place(page, room.place([0, 0, 700, 500], 1.0, false));
    w.does(page, r#"type("Note", "half a thou")"#);
    w.pages.place(page, None);
    w.wait(Duration::from_secs(1));
    w.does(page, r#"press("Say")"#);
    w.news.borrow_mut().clear();
    w.wait(Duration::from_secs(17));
    assert!(!w.heard(page, |n| matches!(n, News::Asleep(_) | News::Loading)));
    let said = w.does(page, r#"press("Say"); return read("css=#out")"#);
    println!("{said}");
    let mut said = said.splitn(4, ' ');
    let mut n = || said.next().and_then(|n| n.parse::<f64>().ok()).expect("a number");
    let (drawn, rang, took) = (n(), n(), n() / 1000.0);
    assert!(took > 16.0 && drawn > took * 40.0, "{drawn} pictures in {took} s");
    assert!(rang > took * 35.0, "{rang} timers in {took} s");
    assert_eq!(said.next(), Some("visible,true,1280,800"), "all the time");
    assert_eq!(w.does(page, r#"return read("Note")"#), "half a thou");

    // Nobody has it any more, so it sleeps as every other.
    w.pages.leave(page, w.agent);
    w.until("its sleep", || w.heard(page, |n| *n == News::Asleep(true)));
}

/// How many threads of this program look at a page for somebody who watches. Each has its name from `eyes.rs`.
fn eyes() -> usize {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    use windows::Win32::System::Threading::*;
    use windows::core::Owned;
    let mut many = 0;
    // SAFETY: a list of what runs and threads that may be gone by now, each closed at the end, and a name that is given back.
    unsafe {
        let list = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).expect("a list"));
        let mut one = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut more = Thread32First(*list, &mut one).is_ok();
        while more {
            if one.th32OwnerProcessID == std::process::id()
                && let Ok(it) = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, one.th32ThreadID)
                && let Ok(name) = GetThreadDescription(*Owned::new(it))
            {
                many += usize::from(name.to_string().is_ok_and(|it| it == "page eyes"));
                let _ = LocalFree(Some(HLOCAL(name.0.cast())));
            }
            more = Thread32Next(*list, &mut one).is_ok();
        }
    }
    many
}

/// Its tab is closed while its talk is in sight or one rests on its line: nobody can end the look any more, so it goes too.
#[test]
fn a_page_that_closes_while_somebody_watches_leaves_no_thread() {
    let (_data, w) = world();
    for rests in [false, true] {
        let page = w.open("/ticks");
        w.look(page, false);
        if rests {
            w.pages.rests_on(page, true)
        } else {
            w.pages.follow(page, true)
        }
        w.until("somebody looks", || eyes() == 1);
        w.until("a picture", || w.heard(page, |n| matches!(n, News::Before { .. })));
        w.pages.close(page);
        w.wait(Duration::from_millis(1500));
        assert_eq!(eyes(), 0, "it is closed, and somebody rested on it: {rests}");
    }
}

/// Who rests on the line of a page over the box sees it at once, also when it rests, and then only what changes.
#[test]
fn a_page_that_one_rests_on_is_seen_and_one_that_sleeps_is_not_woken() {
    let (_data, w) = world();
    let page = w.open("/ticks");
    w.look(page, false);
    let pictures = || {
        let of = |(id, n): &(PageId, News)| match n {
            News::Before { jpeg, .. } if *id == page => Some(nova_pages::bytes(jpeg)),
            _ => None,
        };
        w.news.borrow().iter().filter_map(of).collect::<Vec<_>>()
    };
    w.wait(Duration::from_millis(500));
    assert!(pictures().is_empty(), "nobody rests there");
    w.pages.rests_on(page, true);
    w.until("a picture", || !pictures().is_empty());
    let bytes = pictures().remove(0);
    let (wide, high) = w.size_of(&bytes).expect("one that can be read");
    assert!((1200..=1360).contains(&wide) && high * 8 == wide * 5, "{wide} by {high}");
    assert!(bytes.len() < 400_000, "{}", bytes.len());
    w.news.borrow_mut().clear();
    w.wait(Duration::from_millis(1500));
    assert!(pictures().is_empty(), "nothing changed");
    w.pages.rests_on(page, false);
    w.pages.leave(page, w.agent);
    w.until("its sleep", || w.heard(page, |n| *n == News::Asleep(true)));
    w.news.borrow_mut().clear();
    w.pages.rests_on(page, true);
    w.wait(Duration::from_millis(1000));
    assert!(pictures().is_empty(), "it sleeps, and shows what it showed");
    assert!(!w.heard(page, |n| *n == News::Asleep(false)));
}

#[test]
fn what_an_agent_reads_goes_by_in_the_window() {
    let (_data, w) = world();
    let room = Room::new(w.window);
    let page = w.open_as(Profile::Mine, "/rolls");
    w.pages.place(page, room.place([0, 0, 700, 500], 1.0, false));
    w.does(page, "return read()");
    let far = |n: &News| matches!(n, News::Title(it) if it.strip_prefix("at ").is_some_and(|at| at.len() > 3));
    w.until("the end of the page", || w.heard(page, far));
}

#[test]
fn an_agent_puts_nothing_on_the_persons_screen() {
    let (_data, w) = world();
    let page = w.open("/windows");
    assert_eq!(w.windows(), 0, "asleep it has none");
    w.look(page, false);
    let before = w.windows();
    assert_eq!(w.does(page, r#"press("Right", { button: "right" }); return read("css=#out")"#), "menu");
    w.wait(std::time::Duration::from_millis(300));
    assert_eq!(w.windows(), before, "after a right press");
    assert!(w.fails(page, r#"press("Pick")"#).contains("choose("));
    assert!(w.fails(page, r#"press("Paint")"#).contains("type("));
    assert_eq!(
        w.does(page, r##"type("Paint", "#ff8800"); choose("Pick", "Two"); return read("Paint") + read("Pick")"##),
        "#ff8800Two"
    );
    w.does(page, r#"press("Write"); pause(1)"#);
    assert_eq!(w.windows(), before, "after a link to the mail program");
}

/// The mouse of the window goes to the page that the window says lies under it, and nowhere else.
#[test]
fn the_windows_own_mouse_goes_to_the_page_under_it() {
    let (_data, w) = world();
    let room = Room::new(w.window);
    let page = w.open_as(Profile::Mine, "/tall");
    w.pages.place(page, room.place([100, 50, 700, 500], 1.0, false));
    let read = |what: &str| {
        w.wait(Duration::from_millis(300));
        w.pages.give_back(page);
        let found = w.does(page, &format!("return read('css=#{what}')"));
        w.pages.give_back(page);
        found
    };
    let at = (100 + 90, 50 + 100);
    let press = || {
        w.sends(WM_LBUTTONDOWN, 1, at);
        w.sends(WM_LBUTTONUP, 0, at);
    };
    let wheel = |by: i32| w.sends(WM_MOUSEWHEEL, (by as usize & 0xffff) << 16, w.on_screen(at));
    w.pages.under_pointer(Some(page));
    // A page that just got its place hears nothing yet.
    w.until("the page to hear the mouse", || {
        w.sends(WM_MOUSEMOVE, 0, at);
        w.heard(page, |n| *n == News::Title("hears".into()))
    });
    press();
    assert_eq!(read("p"), "1");
    w.pages.under_pointer(None);
    press();
    w.pages.under_pointer(Some(page));
    assert_eq!(read("p"), "1", "something of the window lay there when it was pressed");
    wheel(-360);
    assert_eq!(read("n"), "1");
    wheel(1200);
    assert_eq!(read("n"), "0");
    // The hand is faster than the next picture of the window.
    w.pages.under_pointer(None);
    wheel(-360);
    w.pages.under_pointer(Some(page));
    assert_eq!(read("n"), "1", "the first turn of the wheel is not lost");
    wheel(1200);
    w.pages.under_pointer(None);
    wheel(-360);
    w.wait(Duration::from_millis(500));
    w.pages.under_pointer(Some(page));
    assert_eq!(read("n"), "0", "one from before is nothing for the page");
}

/// Fingers on a touchpad come as many small turns of a wheel. All of them arrive, and as one even movement: told to go by just as
/// much at once, over `Input.dispatchMouseEvent`, the page came with every tenth picture late and in steps of up to 82 points.
#[test]
fn a_page_goes_with_the_fingers_on_a_touchpad() {
    // As on every computer with a person at it: a server has all movement switched off.
    // SAFETY: each test has its process for itself, and its engine has not begun.
    unsafe { std::env::set_var("NOVA_PAGES_SWITCHES", "--enable-smooth-scrolling") };
    let (_data, w) = world();
    let room = Room::new(w.window);
    let page = w.open_as(Profile::Mine, "/chat?still&alone&tells");
    w.pages.under_pointer(Some(page));
    let mut faults = vec![];
    for (scale, zoom) in [(1.0, 1.0), (1.5, 1.0), (1.0, 1.25)] {
        w.pages.place(page, room.place([40, 60, 900, 640], scale, false));
        w.pages.zoom(page, zoom);
        w.wait(Duration::from_millis(1500));
        w.clear();
        let (at, many, begins) = ((400, 400), 200, std::time::Instant::now());
        w.sends(WM_MOUSEMOVE, 0, at);
        w.wait(Duration::from_millis(200));
        for n in 1..=many {
            w.sends(WM_MOUSEWHEEL, 14 << 16, w.on_screen(at));
            w.wait(Duration::from_millis(200 + 8 * n).saturating_sub(begins.elapsed()));
        }
        let told = || {
            let news = w.news.borrow();
            news.iter().find_map(|(_, it)| match it {
                News::Title(it) => it.strip_prefix("scrolled ").map(str::to_owned),
                _ => None,
            })
        };
        w.until("the page to say how it went", || told().is_some());
        let told = told().expect("what it says");
        let is: serde_json::Value = serde_json::from_str(&told).expect("numbers");
        let n = |it: &serde_json::Value| it.as_f64().expect("a number") * zoom;
        // A notch is three lines of 100 / 3, on every page and at every size.
        let (asks, went, step) = (many as f64 * 14.0 / 120.0 * 100.0, n(&is["went"]), n(&is["step"][1]));
        println!("scale {scale}, zoom {zoom}: asked {asks:.0}, went {went:.0}, steps of up to {step:.0}; {told}");
        // In 19 of 20 pictures it goes by two turns, 47 points, and a slow computer leaves one out now and then.
        if (went - asks).abs() > 3.0 || step > 50.0 {
            faults.push(format!("scale {scale}, zoom {zoom}: {went:.0} of {asks:.0}, steps of up to {step:.0}"));
        }
    }
    assert!(faults.is_empty(), "{faults:?}");
}

/// The window drew itself anew for each turn of the wheel over a page, 250 times in four seconds, and the page waited for it.
#[test]
fn a_wheel_over_a_page_is_the_pages_alone() {
    let (_data, w) = world();
    let room = Room::new(w.window);
    let page = w.open_as(Profile::Mine, "/tall");
    w.pages.place(page, room.place([100, 50, 700, 500], 1.0, false));
    let at = (300, 300);
    let wheel = |by: i32| w.sends(WM_MOUSEWHEEL, (by as usize & 0xffff) << 16, w.on_screen(at));
    w.sends(WM_MOUSEMOVE, 0, at);
    w.pages.under_pointer(Some(page));
    w.wait(Duration::from_millis(400));
    world::wheels();
    for _ in 0..10 {
        wheel(-120);
    }
    assert_eq!(world::wheels(), 0, "the window has nothing to do with it");
    // The pointer went on, and the window has not said yet what lies there.
    w.sends(WM_MOUSEMOVE, 0, (20, 20));
    wheel(-120);
    assert_eq!(world::wheels(), 1, "it may be the window's");
    w.pages.under_pointer(None);
    w.wait(Duration::from_millis(400));
    wheel(-120);
    assert_eq!(world::wheels(), 1, "nothing of a page lies there");
}

/// By its thumb, as in every browser, from its end up to where one lets go.
#[test]
fn the_bar_of_a_page_goes_with_the_hand() {
    let (_data, w) = world();
    let room = Room::new(w.window);
    let page = w.open_as(Profile::Mine, "/chat?still&alone&tells=place");
    w.pages.under_pointer(Some(page));
    let stands = || {
        let news = w.news.borrow();
        news.iter().rev().find_map(|(_, it)| match it {
            News::Title(it) => it.strip_prefix("stands ").map(str::to_owned),
            _ => None,
        })
    };
    let mut faults = vec![];
    for scale in [1.0, 1.5] {
        w.pages.place(page, room.place([40, 60, 900, 640], scale, false));
        w.wait(Duration::from_millis(1000));
        // To its end.
        w.sends(WM_MOUSEMOVE, 0, (400, 400));
        w.clear();
        for _ in 0..40 {
            w.sends(WM_MOUSEWHEEL, (-12_000_i32 as usize & 0xffff) << 16, w.on_screen((400, 400)));
        }
        w.wait(Duration::from_millis(1500));
        let from = stands();
        // The bar is 14 wide and its thumb at least 40 high.
        let of = |it: f64| (it * scale) as i32;
        let (x, low) = (40 + 900 - of(7.0), 60 + 640 - of(20.0));
        w.sends(WM_MOUSEMOVE, 0, (x, low));
        w.sends(WM_LBUTTONDOWN, 1, (x, low));
        w.clear();
        for n in 1..=30 {
            w.sends(WM_MOUSEMOVE, 1, (x, low - 10 * n));
            w.wait(Duration::from_millis(16));
        }
        w.sends(WM_LBUTTONUP, 0, (x, low - 300));
        w.wait(Duration::from_millis(600));
        let to = stands();
        let part = to.as_ref().and_then(|it| {
            let mut it = it.split(' ').filter_map(|it| it.parse::<f64>().ok());
            Some(it.next()? / it.next()?)
        });
        println!("scale {scale}: from {from:?} to {to:?}");
        // The thumb went 300 of its 600 dots.
        if !part.is_some_and(|it| (0.4..0.6).contains(&it)) {
            faults.push(format!("scale {scale}: from {from:?} to {to:?}"));
        }
    }
    assert!(faults.is_empty(), "{faults:?}");
}

/// The bar of a page is pulled, or words are marked in it: the window drew itself anew for each step of the hand.
#[test]
fn what_is_pulled_in_a_page_is_the_pages_alone() {
    let (_data, w) = world();
    let room = Room::new(w.window);
    let page = w.open_as(Profile::Mine, "/tall");
    w.pages.place(page, room.place([100, 50, 700, 500], 1.0, false));
    w.sends(WM_MOUSEMOVE, 0, (300, 300));
    w.pages.under_pointer(Some(page));
    w.wait(Duration::from_millis(400));
    let pulls = || (0..10).for_each(|n| w.sends(WM_MOUSEMOVE, 1, (300, 310 + 5 * n)));
    w.sends(WM_LBUTTONDOWN, 1, (300, 300));
    world::moves();
    pulls();
    assert_eq!(world::moves(), 0, "the window has nothing to do with it");
    w.sends(WM_LBUTTONUP, 0, (300, 355));
    w.sends(WM_MOUSEMOVE, 0, (300, 356));
    assert_eq!(world::moves(), 1, "the hand is free again");
    // What is taken in the window and pulled across the page stays the window's.
    w.pages.under_pointer(None);
    w.sends(WM_LBUTTONDOWN, 1, (20, 20));
    w.pages.under_pointer(Some(page));
    pulls();
    assert_eq!(world::moves(), 10, "it is the window's");
    w.sends(WM_LBUTTONUP, 0, (300, 355));
}

#[test]
fn a_page_out_of_sight_is_watched_where_it_is_not() {
    let (_data, w) = world();
    let page = w.pages.open(ACCOUNT, &w.site.at("/paints"));
    w.pages.watch(page, Some(Watch { wide: 640, high: 400, every: Duration::from_millis(200) }));
    w.until("its last picture", || w.seen(page).last().is_some_and(|(jpeg, _)| w.colour(jpeg) == Some(0x008000)));
    let seen = w.seen(page);
    println!("{} pictures", seen.len());
    assert!((4..=16).contains(&seen.len()), "a few a second in two seconds, not {}", seen.len());
    assert!(seen.iter().all(|(_, size)| *size == [1280.0, 800.0]), "{:?}", seen[0].1);
    assert_eq!(w.windows_on_a_screen(), 0, "what the engine has for it is nowhere to be pressed on");

    // The final screencast refresh may still be in flight after the first green picture.
    let mut last = std::time::Instant::now();
    let mut before = seen.len();
    w.until("the last refresh to settle", || {
        let count = w.news.borrow().iter().filter(|(p, n)| *p == page && matches!(n, News::Seen { .. })).count();
        if count != before {
            before = count;
            last = std::time::Instant::now();
        }
        last.elapsed() >= Duration::from_millis(800)
    });
    assert!((4..=16).contains(&before), "{before} including the last refresh");
    w.wait(Duration::from_secs(2));
    assert_eq!(w.seen(page).len(), before);

    // Another site is drawn by another program.
    w.pages.go(page, &w.site.at("/loud").replace("127.0.0.1", "localhost"));
    w.until("the other site", || w.seen(page).last().is_some_and(|(jpeg, _)| w.colour(jpeg) == Some(0xff00ff)));

    w.pages.watch(page, None);
    w.wait(Duration::from_millis(300));
    let before = w.seen(page).len();
    w.pages.go(page, &w.site.at("/paints"));
    w.wait(Duration::from_secs(1));
    assert_eq!(w.seen(page).len(), before, "nobody looks any more");
}

/// A chat takes its messages for read as soon as it believes that somebody has it in front.
#[test]
fn a_page_in_the_window_is_not_in_front_because_glass_shows_it() {
    let (_data, w) = world();
    let room = Room::new(w.window);
    let page = w.pages.open(ACCOUNT, &w.site.at("/reads"));
    let watch = Watch { wide: 640, high: 400, every: Duration::from_millis(100) };
    let is = |what: &str| w.heard(page, |n| matches!(n, News::Title(it) if it == what));
    w.until("one that nobody uses", || is("rests"));
    w.pages.watch(page, Some(watch));
    w.until("one that is used from far away", || is("reads"));
    w.news.borrow_mut().clear();
    w.pages.watch(page, None);
    w.pages.place(page, room.place([0, 0, 700, 500], 1.0, false));
    w.until("one that nobody uses any more", || is("rests"));
    w.news.borrow_mut().clear();
    w.pages.watch(page, Some(watch));
    w.until("its picture", || !w.seen(page).is_empty());
    w.wait(Duration::from_millis(500));
    assert!(!is("reads"));
}

/// The small picture on a card, and how a page looked before it was changed.
#[test]
fn a_page_that_nobody_sees_has_a_picture() {
    let (_data, w) = world();
    let page = w.open("/loud");
    let still = std::rc::Rc::new(std::cell::RefCell::new(None));
    let to = still.clone();
    w.pages.still(page, move |jpeg| *to.borrow_mut() = Some(jpeg));
    w.until("its picture", || still.borrow().is_some());
    let jpeg = still.take().flatten().expect("a picture");
    assert_eq!(w.colour_of(&jpeg), Some(0xff00ff));
}

#[test]
fn a_keyboard_popup_keeps_its_opener_after_a_middle_click_on_blank_space() {
    let (_data, w) = world();
    let room = Room::new(w.window);
    let page = w.open_as(Profile::Mine, "/key-popup");
    w.pages.place(page, room.place([0, 0, 700, 500], 1.0, false));
    let at = (300, 200);
    w.until("the pointer over blank space", || {
        touch(&w, page, Does::Move, at);
        w.heard(page, |n| matches!(n, News::Title(title) if title == "ready"))
    });
    for does in [Does::Down(Button::Middle), Does::Up(Button::Middle)] {
        let held = [false, false, matches!(does, Does::Down(_))];
        w.pages.mouse(page, Mouse { does, at, held, ctrl: false, shift: false });
    }
    w.until("middle", || w.heard(page, |n| matches!(n, News::Title(title) if title == "middle")));
    w.pages.key(page, "Tab");
    w.pages.key(page, "Enter");
    w.until("the popup", || w.heard(page, |n| matches!(n, News::Opened { .. } | News::Link { .. })));
    assert!(!w.heard(page, |n| matches!(n, News::Link { .. })), "the earlier click stole the popup");
    assert!(
        w.heard(page, |n| matches!(n, News::Opened { address, behind: false, .. } if *address == w.site.at("/child")))
    );
    w.until("signed in", || w.heard(page, |n| matches!(n, News::Title(title) if title == "signed in")));
}

#[test]
fn a_link_pressed_with_ctrl_or_the_middle_button_opens_behind() {
    modified_links(Duration::ZERO);
}

#[test]
fn a_link_held_before_release_still_opens_in_the_requested_tab() {
    modified_links(Duration::from_millis(720));
}

fn modified_links(hold: Duration) {
    let (_data, w) = world();
    let room = Room::new(w.window);
    let page = w.open_as(Profile::Mine, "/links");
    w.pages.place(page, room.place([0, 0, 700, 500], 1.0, false));
    // Loaded can precede the first frame that accepts the person's mouse.
    w.until("the pointer over the first link", || {
        touch(&w, page, Does::Move, (50, 50));
        w.heard(page, |n| matches!(n, News::Title(title) if title == "over one"))
    });
    let press = |ctrl: bool, shift: bool, button: Button, at: (i32, i32)| {
        for does in [Does::Down(button), Does::Up(button)] {
            let down = matches!(does, Does::Down(_));
            let held = [down && button == Button::Left, false, down && button == Button::Middle];
            w.pages.mouse(page, Mouse { does, at, held, ctrl, shift });
            if down && !hold.is_zero() {
                w.wait(hold);
            }
        }
    };
    let opened = || -> Vec<(String, bool)> {
        let news = w.news.borrow();
        let all = news.iter().filter_map(|(_, n)| match n {
            News::Opened { address, behind, .. } => Some((address.rsplit('/').next()?.to_owned(), *behind)),
            News::Link { address, front } => Some((address.rsplit('/').next()?.to_owned(), !*front)),
            _ => None,
        });
        all.collect()
    };
    let presses = [
        (true, false, Button::Left, 50, ("one", true)),
        (false, false, Button::Middle, 250, ("two", true)),
        (true, true, Button::Left, 50, ("one", false)),
        (false, true, Button::Middle, 250, ("two", false)),
        (false, false, Button::Left, 250, ("two", false)),
    ];
    for (i, (ctrl, shift, button, down, (to, behind))) in presses.into_iter().enumerate() {
        press(ctrl, shift, button, (50, down));
        w.until("a new page", || opened().len() > i);
        assert_eq!(opened()[i], (to.to_owned(), behind));
    }
}
