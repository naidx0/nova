//! Pages that do not come. The engine of Windows has a page of its own for that, in the look of Edge, and tries again by itself.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use nova_pages::*;

use crate::world;

/// A port at which nobody answers, and that is still free when somebody takes it seconds later. One that the system gives out goes
/// to the next who asks for any, and every page that loads does.
fn free() -> u16 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let mut some = (0..1_000).map(|_| (std::process::id() % 12_000) * 7 + NEXT.fetch_add(1, Ordering::Relaxed));
    let of = |n: u32| 20_000 + (n % 12_000) as u16;
    some.find(|n| TcpListener::bind(("127.0.0.1", of(*n))).is_ok()).map(of).expect("a port")
}

/// "On Windows it looks like it's loading Edge." Nova says why, once, and the page is there as soon as somebody answers.
#[test]
fn nova_says_why_a_page_did_not_come_and_it_comes_when_somebody_answers() {
    let (_data, w) = world();
    let (page, port) = (w.open_as(Profile::Mine, "/me"), free());
    // In sight: one that nobody looks at sleeps, and then the engine tries nothing.
    let room = crate::world::Room::new(w.window);
    w.pages.place(page, room.place([0, 0, 700, 500], 1.0, false));
    w.clear();
    w.pages.go(page, &format!("http://127.0.0.1:{port}/"));
    let why = News::Failed("Couldn't load the page: the site isn't responding.".into());
    w.until("why it did not come", || w.heard(page, |n| *n == why));
    w.clear();
    // The engine tries again after a second. Nothing comes and goes for that.
    w.wait(Duration::from_secs(4));
    assert!(
        !w.heard(page, |n| matches!(n, News::Loading | News::Loaded { .. } | News::Failed(_))),
        "{:?}",
        w.news.borrow()
    );
    let site = TcpListener::bind(("127.0.0.1", port)).expect("the same port");
    std::thread::spawn(move || {
        for mut one in site.incoming().flatten() {
            _ = one.read(&mut [0; 4096]);
            let words = "<title>There</title>It is there";
            _ = write!(one, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{words}", words.len());
        }
    });
    // The engine tries again after 1, 5 and 30 seconds. On a busy computer two of them are over before somebody answers.
    w.until_within(Duration::from_secs(60), "the page", || w.heard(page, |n| *n == News::Loaded { ok: true }));
    let all = w.news.borrow();
    let at = |so: &News| all.iter().position(|(id, n)| *id == page && n == so);
    assert!(at(&News::Loading) < at(&News::Loaded { ok: true }), "the window hears that it loads: {all:?}");
}

/// The engine draws none of its own pages for that, which are those of Edge. `ERR_` stands on each of them, in every language.
#[test]
fn a_page_that_does_not_come_shows_no_page_of_edge() {
    let (_data, w) = world();
    let (page, shut) = (w.open("/me"), free());
    let program = format!(
        r##"try {{ goto("http://127.0.0.1:{shut}/") }} catch {{ say("it did not come") }}
        try {{ waitFor("ERR_", 4); return "a page of Edge" }} catch {{ return "nothing" }}"##
    );
    assert_eq!(w.does(page, &program), "it did not come\nnothing");
    w.until("Nova says it", || w.heard(page, |n| matches!(n, News::Failed(_))));
    // The next one is there as always.
    w.does(page, &format!(r##"goto("{}")"##, w.site.at("/me")));
}

/// The person who presses "Try again" sees that it does.
#[test]
fn trying_again_says_that_it_loads_and_why_it_did_not_come() {
    let (_data, w) = world();
    let (page, port) = (w.open_as(Profile::Mine, "/me"), free());
    w.pages.go(page, &format!("http://127.0.0.1:{port}/"));
    w.until("why", || w.heard(page, |n| matches!(n, News::Failed(_))));
    w.clear();
    w.pages.reload(page);
    w.until("why, once more", || w.heard(page, |n| matches!(n, News::Failed(_))));
    assert!(w.heard(page, |n| *n == News::Loading));
}

/// Nobody is told off for what they did on purpose, and a file that came is no page that did not.
#[test]
fn what_one_stops_or_leaves_and_a_file_that_comes_are_no_page_that_did_not_come() {
    let (_data, w) = world();
    let page = w.open_as(Profile::Mine, "/me");
    let fails = || w.heard(page, |n| matches!(n, News::Failed(_)));
    w.clear();
    w.pages.go(page, &w.site.at("/never"));
    w.until("that it loads", || w.heard(page, |n| *n == News::Loading));
    w.wait(Duration::from_millis(500));
    w.pages.stop(page);
    w.until("the end of it", || w.heard(page, |n| *n == News::Loaded { ok: false }));
    w.wait(Duration::from_secs(2));
    assert!(!fails(), "one stops it: {:?}", w.news.borrow());
    w.clear();
    w.pages.go(page, &w.site.at("/never"));
    w.until("that it loads", || w.heard(page, |n| *n == News::Loading));
    w.wait(Duration::from_millis(500));
    w.pages.go(page, &w.site.at("/words"));
    w.until("the other page", || w.heard(page, |n| *n == News::Loaded { ok: true }));
    w.wait(Duration::from_secs(2));
    assert!(!fails(), "one leaves it: {:?}", w.news.borrow());
    w.clear();
    w.pages.go(page, &w.site.at("/file"));
    w.until("the file", || w.heard(page, |n| matches!(n, News::Download { state: Download::Done, .. })));
    w.wait(Duration::from_secs(1));
    assert!(!fails(), "a file: {:?}", w.news.borrow());
}

/// A site whose proof nobody knows, as somebody has it who builds one on their own computer.
struct Unproven(Child);

impl Drop for Unproven {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

impl Unproven {
    fn new(folder: &std::path::Path, port: u16) -> Self {
        let with_git = r"C:\Program Files\Git\usr\bin\openssl.exe";
        let openssl = if std::path::Path::new(with_git).exists() { with_git } else { "openssl" };
        let run = |words: &str| {
            let mut it = Command::new(openssl);
            it.args(words.split(' ')).current_dir(folder);
            it.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            it
        };
        let made =
            run("req -x509 -newkey rsa:2048 -nodes -keyout key.pem -out it.pem -days 2 -subj /CN=localhost").status();
        assert!(made.expect("openssl").success());
        let it = run(&format!("s_server -www -key key.pem -cert it.pem -accept {port}")).spawn().expect("a site");
        let end = Instant::now() + Duration::from_secs(20);
        while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            assert!(Instant::now() < end, "the site does not start");
            std::thread::sleep(Duration::from_millis(50));
        }
        Self(it)
    }
}

/// There the page of the engine is the only way on, so it stays and nothing lies over it.
#[test]
fn a_site_that_proves_nothing_still_has_the_way_on_that_the_engine_gives() {
    let (data, w) = world();
    let folder = data.path().join("site");
    std::fs::create_dir_all(&folder).expect("a folder");
    let (page, port) = (w.open("/me"), free());
    let _site = Unproven::new(&folder, port);
    let program = format!(
        r##"try {{ goto("https://localhost:{port}/") }} catch {{ say("it did not come") }}
        try {{ waitFor("ERR_CERT", 6); return "a way on" }} catch {{ return "nothing but: " + read() }}"##
    );
    assert_eq!(w.does(page, &program), "it did not come\na way on");
    assert!(!w.heard(page, |n| matches!(n, News::Failed(_))), "{:?}", w.news.borrow());
}
