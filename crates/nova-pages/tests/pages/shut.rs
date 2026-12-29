//! A small page that an agent wrote is shut in, in the engine itself. The same on every system.

use std::time::Duration;

use nova_pages::*;

use crate::world;
use crate::world::{ACCOUNT, World};

/// As in `agent.rs`.
#[cfg(target_os = "macos")]
pub const ALL: &[(&str, fn())] = &[
    ("a_small_page_has_no_way_out", a_small_page_has_no_way_out),
    ("a_small_page_calls_nobody", a_small_page_calls_nobody),
    ("a_small_page_says_how_high_it_is_and_no_word_by_itself", a_small_page_says_how_high_it_is_and_no_word_by_itself),
];

pub fn last(w: &World, id: PageId) -> Option<Shut> {
    let news = w.news.borrow();
    let titles = news.iter().rev().filter(|(page, _)| *page == id);
    titles.filter_map(|(_, news)| if let News::Title(title) = news { Shut::read(title) } else { None }).next()
}

fn open(w: &World, html: &str) -> PageId {
    let id = w.pages.open(ACCOUNT, &shut_in(html, "html{background:#111;color:#eee}", &[], 640).expect("it is short"));
    w.until("the small page", || last(w, id).is_some_and(|it| it.high > 0.0));
    id
}

/// Those that need no press in any page.
const FREE: [&str; 20] = [
    "picture", "fetch", "beacon", "events", "script", "style", "frame", "form", "socket", "object", "film", "top",
    "parent", "inner", "itself", "again", "drawn", "import", "ground", "module",
];
/// Those that go away themselves, some time after they said how high they are.
const GO: [&str; 4] = ["itself", "again", "data", "blob"];

/// It tries this, and then it grows.
fn page(does: &str) -> String {
    format!(
        "<body><script>const add = (what, with_) => document.body.appendChild(Object.assign(document.createElement(what), with_))
         setTimeout(() => {{ try {{ {does} }} catch {{}}
         document.body.insertAdjacentHTML('beforeend', '<p style=\"margin:0;height:333px\">') }}, 50)</script>"
        )
}

fn plain(html: &str) -> String {
    html.bytes().map(|it| format!("%{it:02X}")).collect()
}

/// All the ways that a page has to reach somebody. What it tries last says how high it is, so all of them were tried.
#[cfg_attr(windows, test)]
fn a_small_page_has_no_way_out() {
    let (_data, w) = world();
    let to = |what: &str| w.site.at(&format!("/out-{what}"));
    let tries = [
        ("picture", format!("new Image().src = '{}'", to("picture"))),
        ("fetch", format!("fetch('{}', {{ mode: 'no-cors' }}).catch(() => 0)", to("fetch"))),
        ("beacon", format!("navigator.sendBeacon('{}', 'x')", to("beacon"))),
        ("socket", format!("new WebSocket('{}')", to("socket").replace("http:", "ws:"))),
        ("events", format!("new EventSource('{}')", to("events"))),
        ("script", format!("add('script', {{ src: '{}' }})", to("script"))),
        ("style", format!("add('link', {{ rel: 'stylesheet', href: '{}' }})", to("style"))),
        ("ahead", format!("add('link', {{ rel: 'prefetch', href: '{}' }})", to("ahead"))),
        ("frame", format!("add('iframe', {{ src: '{}' }})", to("frame"))),
        ("object", format!("add('object', {{ data: '{}' }})", to("object"))),
        ("film", format!("add('video', {{ src: '{}' }})", to("film"))),
        ("window", format!("open('{}')", to("window"))),
        ("link", format!("add('a', {{ href: '{}', target: '_blank' }}).click()", to("link"))),
        ("above", format!("add('a', {{ href: '{}', target: '_top' }}).click()", to("above"))),
        ("file", format!("add('a', {{ href: '{}', download: 'x' }}).click()", to("file"))),
        ("form", format!("add('form', {{ action: '{}', method: 'post' }}).submit()", to("form"))),
        ("top", format!("top.location = '{}'", to("top"))),
        ("parent", format!("parent.document.title = 'nova'; fetch('{}')", to("parent"))),
        ("worker", format!("new Worker(URL.createObjectURL(new Blob([`fetch('{}')`])))", to("worker"))),
        ("inner", format!("add('iframe', {{ srcdoc: `<img src=\"{}\">` }})", to("inner"))),
        ("itself", format!("location = '{}'", to("itself"))),
        ("again", format!("add('meta', {{ httpEquiv: 'refresh', content: '0;url={}' }})", to("again"))),
        ("data", format!("location = 'data:text/html,<img src=\"{}\">'", to("data"))),
        (
            "blob",
            format!(
                "location = URL.createObjectURL(new Blob(['<img src=\"{}\">'], {{ type: 'text/html' }}))",
                to("blob")
            ),
        ),
        (
            "drawn",
            format!("document.body.insertAdjacentHTML('beforeend', `<svg><image href='{}'/></svg>`)", to("drawn")),
        ),
        ("import", format!("add('style', {{ textContent: `@import '{}';` }})", to("import"))),
        ("ground", format!("add('style', {{ textContent: `body {{ background: url({}) }}` }})", to("ground"))),
        ("module", format!("import('{}').catch(() => 0)", to("module"))),
        ("ping", format!("add('a', {{ href: '#', ping: '{}' }}).click()", to("ping"))),
    ];
    for (name, does) in &tries {
        let html = page(does);
        let id = w.pages.open(ACCOUNT, &shut_in(&html, "", &[], 640).expect("it is short"));
        w.until(name, || {
            last(&w, id).is_some_and(|it| it.high >= 333.0)
                || GO.contains(name) && w.heard(id, |n| matches!(n, News::Loaded { .. }))
        });
        w.wait(Duration::from_millis(if GO.contains(name) { 900 } else { 250 }));
        assert!(
            !w.heard(id, |n| matches!(n, News::Opened { .. } | News::Download { .. } | News::Link { .. })),
            "{name}"
        );
        assert_eq!(w.site.asked(), Vec::<String>::new(), "{name} came out");
        w.pages.close(id);
    }
    // Not shut in, the very same page comes out.
    for (name, does) in tries.iter().filter(|it| FREE.contains(&it.0)) {
        let id = w.open("/quiet");
        // On Windows a film that nobody could see is not fetched.
        w.looks(id);
        w.pages.go(id, &format!("data:text/html,{}", plain(&page(does))));
        w.until(name, || w.site.heard("127.0.0.1", &format!("/out-{name}")));
        w.pages.close(id);
    }
}

/// What no policy of a page's own holds: a call to another computer, and a line that is opened before anything is asked.
#[cfg_attr(windows, test)]
fn a_small_page_calls_nobody() {
    let (_data, w) = world();
    let ear = std::net::UdpSocket::bind("127.0.0.1:0").expect("a port");
    ear.set_nonblocking(true).expect("it does not wait");
    let door = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    door.set_nonblocking(true).expect("it does not wait");
    let (ear_at, door_at) = (ear.local_addr().expect("its place"), door.local_addr().expect("its place"));
    let came = || ear.recv_from(&mut [0; 2048]).is_ok();
    let call = format!(
        "const it = new RTCPeerConnection({{ iceServers: [{{ urls: 'stun:{ear_at}' }}] }}); it.createDataChannel('x');
         it.createOffer().then((o) => it.setLocalDescription(o));"
    );
    let near = format!("add('link', {{ rel: 'preconnect', href: 'http://{door_at}' }})");
    // Also from a frame that it makes, where everything is new.
    let inner = format!("add('iframe', {{ srcdoc: `<script>{call}<\\/script>` }})");
    // And from one that is empty, before anything of ours could run in it.
    let empty = format!(
        "const frame = document.createElement('iframe'); document.body.append(frame);
         const RTCPeerConnection = frame.contentWindow.RTCPeerConnection; {call}"
    );
    for does in [&call, &inner, &empty, &near] {
        let id = w.pages.open(ACCOUNT, &shut_in(&page(does), "", &[], 640).expect("it is short"));
        w.until("it tried", || last(&w, id).is_some_and(|it| it.high >= 333.0));
        w.wait(Duration::from_millis(1500));
        assert!(!came(), "somebody was called: {does}");
        assert!(door.accept().is_err(), "a line was opened: {does}");
        w.pages.close(id);
    }
    // Not shut in, both come out.
    let id = w.open("/quiet");
    w.pages.go(id, &format!("data:text/html,{}", plain(&page(&call))));
    w.until("the call", came);
    w.pages.go(id, &format!("data:text/html,{}", plain(&page(&near))));
    w.until("the line", || door.accept().is_ok());
}

#[cfg_attr(windows, test)]
fn a_small_page_says_how_high_it_is_and_no_word_by_itself() {
    let (_data, w) = world();
    let id = open(&w, "<body><p style='margin:0;height:120px'>x</p><script>nova.say('Buy it')</script>");
    assert_eq!(last(&w, id).expect("it said").high, 120.0);
    let id = open(
        &w,
        "<body><p style='margin:0;height:50px'>x</p><script>nova.say('Buy it');
         setTimeout(() => document.querySelector('p').style.height = '90px', 300)</script>",
    );
    w.until("it grew", || last(&w, id).is_some_and(|it| it.high == 90.0));
    assert_eq!(last(&w, id).expect("it said").said, (0, String::new()), "nobody pressed");
    // Who has no origin keeps nothing, and reads nothing of another page.
    let id = open(
        &w,
        "<body><p style='margin:0;height:10px'></p><script>{ let n = 0;
         for (const it of [() => localStorage.x, () => document.cookie, () => indexedDB.open('x').onerror, () => top.document])
             try { it() } catch { n += 1 }
         document.querySelector('p').style.height = `${n * 100 + (origin === 'null' ? 1 : 0)}px` }</script>",
    );
    let high = last(&w, id).expect("it said").high;
    assert!(high == 301.0 || high == 401.0, "{high}");
}
