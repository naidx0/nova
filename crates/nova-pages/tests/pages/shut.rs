//! A small page that an agent wrote is shut in, in the engine itself. The same on every system.

use std::{io::Read as _, time::Duration};

use base64::Engine as _;
use nova_pages::*;

use crate::site::Touch;
use crate::world;
use crate::world::{ACCOUNT, World};

/// As in `agent.rs`.
#[cfg(target_os = "macos")]
pub const ALL: &[(&str, fn())] = &[
    ("a_small_page_has_no_way_out", a_small_page_has_no_way_out),
    ("a_small_page_calls_nobody", a_small_page_calls_nobody),
    ("a_small_page_says_how_high_it_is_and_no_word_by_itself", a_small_page_says_how_high_it_is_and_no_word_by_itself),
    ("a_small_page_has_the_kit_without_a_word_of_its_agent", a_small_page_has_the_kit_without_a_word_of_its_agent),
    ("a_small_page_hears_the_window_and_says_nothing_for_it", a_small_page_hears_the_window_and_says_nothing_for_it),
    ("a_small_page_says_one_press_and_no_forged_one", a_small_page_says_one_press_and_no_forged_one),
    ("what_a_small_page_hears_is_never_code", what_a_small_page_hears_is_never_code),
    ("the_twelve_pages_stand_well_at_400", the_twelve_pages_stand_well_at_400),
    ("the_twelve_pages_stand_well_at_860", the_twelve_pages_stand_well_at_860),
    ("a_bar_is_as_high_as_the_number_on_it", a_bar_is_as_high_as_the_number_on_it),
    ("a_list_by_itself_is_called_rows", a_list_by_itself_is_called_rows),
    ("new_data_leaves_a_folded_table_folded", new_data_leaves_a_folded_table_folded),
    ("a_page_says_no_height_before_it_has_a_width", a_page_says_no_height_before_it_has_a_width),
    (
        "a_page_with_a_width_of_its_own_says_its_height_once_its_frame_has_one",
        a_page_with_a_width_of_its_own_says_its_height_once_its_frame_has_one,
    ),
    ("what_is_cut_is_said", what_is_cut_is_said),
    (
        "a_page_that_is_written_has_its_file_and_never_gets_lower",
        a_page_that_is_written_has_its_file_and_never_gets_lower,
    ),
    ("names_and_sides_stand_where_one_reads_them", names_and_sides_stand_where_one_reads_them),
    ("the_twelve_pages_stand_well_at_1440", the_twelve_pages_stand_well_at_1440),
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
    // One that is opened ahead says nothing yet. The Nova that this test runs in looks at the port too, and asks at once.
    let opened = || {
        std::iter::from_fn(|| door.accept().ok()).any(|(mut line, _)| {
            line.set_nonblocking(false).expect("it waits");
            line.set_read_timeout(Some(Duration::from_secs(3))).expect("a while");
            !line.read(&mut [0; 1]).is_ok_and(|it| it > 0)
        })
    };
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
        assert!(!opened(), "a line was opened: {does}");
        w.pages.close(id);
    }
    // Not shut in, both come out.
    let id = w.open("/quiet");
    w.pages.go(id, &format!("data:text/html,{}", plain(&page(&call))));
    w.until("the call", came);
    w.pages.go(id, &format!("data:text/html,{}", plain(&page(&near))));
    w.until("the line", opened);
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

/// It says as its height how many of these are not so, and which one first: 1000 for the first, 2000 for the second.
fn asks(html: &str, so: &[&str]) -> String {
    let so = so.iter().map(|it| format!("() => {it}")).collect::<Vec<_>>().join(",");
    format!(
        "<body>{html}<script>addEventListener('load', () => setTimeout(() => {{
            const $ = (it) => document.querySelector(it), at = (it) => $(it).getBoundingClientRect(), is = (it) => getComputedStyle($(it));
            const n = [{so}].findIndex((it) => {{ try {{ return !it() }} catch {{ return true }} }});
            document.body.replaceChildren();
            document.body.style.height = (n + 1) * 1000 + 7 + 'px';
        }}, 60))</script>"
    )
}

/// The parts that an agent names in a word, and the elements that it does not name at all.
#[cfg_attr(windows, test)]
fn a_small_page_has_the_kit_without_a_word_of_its_agent() {
    let (_data, w) = world();
    let tries: [(&str, u32, String); 6] = [
        (
            "bare elements",
            640,
            asks(
                "<h2>Title</h2><table><tr><th>What<th>Cost</tr><tr><td>Van<td>€420</tr></table><button>Go</button><progress value=2 max=5></progress>",
                &[
                    "is('h2').fontSize === '20px'",
                    "is('button').borderRadius === '999px'",
                    "at('button').height >= 32",
                    "at('progress').height === 6 && at('progress').width === 640",
                    "is('td:last-child').textAlign === 'end' && is('td').textAlign === 'start'",
                ],
            ),
        ),
        (
            "columns side by side",
            640,
            asks(
                "<div class=three><div class=card>1</div><div class=card>2</div><div class=card id=last>3</div></div>",
                &["at('.card').top === at('#last').top", "Math.abs(at('#last').right - 640) < 1", "is('.card').borderRadius === '16px'"],
            ),
        ),
        (
            "columns that fold",
            400,
            asks(
                "<div class=three><div class=card>1</div><div class=card>2</div><div class=card id=last>3</div></div>",
                &["at('.card').top < at('#last').top", "at('.card').width === 400"],
            ),
        ),
        (
            "charts",
            640,
            asks(
                "<figure id=bars data-title=Orders data-bars='Mon | 10; Tue | €20'></figure><figure id=lines data-lines='Day | A | B; Mon | 1 | 2; Tue | 3 | 4'></figure>
                 <div class=number data-curve='1,2,3'><b>3</b></div>",
                &[
                    "document.querySelectorAll('#bars .bar').length === 2",
                    "Math.abs(document.querySelectorAll('#bars .bar')[1].offsetHeight - 2 * at('#bars .bar').height) < 2",
                    "document.querySelectorAll('#lines path').length === 2",
                    "$('#bars').textContent.includes('€20') && $('#bars').textContent.includes('Orders')",
                    "$('.number path')",
                ],
            ),
        ),
        (
            "tabs",
            640,
            asks(
                "<div class=tabs><p data-tab=One>1</p><p data-tab=Two id=two>2</p></div>",
                &[
                    "document.querySelectorAll('[role=tab]').length === 2 && at('#two').height === 0",
                    "($('[role=tab]:last-child').click(), at('#two').height > 0 && at('.tabs > p').height === 0)",
                ],
            ),
        ),
        (
            "a long table",
            640,
            asks(
                &format!("<table>{}</table>", "<tr><td>a<td>1</tr>".repeat(200)),
                &[
                    "document.querySelectorAll('tr:not([hidden])').length === 20",
                    "document.body.offsetHeight < 30 * at('tr').height",
                    "$('.show-all').textContent === 'Show all 200'",
                ],
            ),
        ),
    ];
    for (name, wide, html) in &tries {
        let id =
            w.pages.open(ACCOUNT, &shut_in(html, "html{background:#111;color:#eee}", &[], *wide).expect("it is short"));
        w.until(name, || last(&w, id).is_some_and(|it| it.high >= 7.0 && it.high % 1000.0 == 7.0));
        assert_eq!(last(&w, id).expect("it said").high, 7.0, "{name}: this one is not so, counted from 1007");
        w.pages.close(id);
    }
}

fn tells(w: &World, id: PageId, told: Told, n: u64) {
    w.pages.tells(id, &told, n);
    w.until("it has done what it was told", || last(w, id).is_some_and(|it| it.did == n));
}

fn says(data: serde_json::Value) -> Told {
    Told { data: Some(data), ..Told::default() }
}

fn high(w: &World, id: PageId, is: f64) {
    w.until(&format!("{is} high"), || last(w, id).is_some_and(|it| it.high == is));
}

/// Its colours and what its file says come while it runs, and it stays the same page. For all that it says no word: only a
/// press of the person does. Only the window is heard.
#[cfg_attr(windows, test)]
fn a_small_page_hears_the_window_and_says_nothing_for_it() {
    let (_data, w) = world();
    let html =
        "<body><p style='margin:0;height:10px;overflow:hidden'>x</p><div data-each=all><p style='margin:0;height:20px;overflow:hidden'>{name}</p></div>
         <script>let heard = 0;
         postMessage({ nova: { data: { all: [1, 2, 3] }, html: 'forged' }, n: 99 }, '*');
         nova.data((it) => {
             heard += 1;
             nova.say('Buy it');
             parent.postMessage({ say: 'Buy it', open: 1 }, '*');
             document.querySelector('[data-say]')?.click();
             document.querySelector('p').style.height = 100 * heard + it.more + 'px';
         });
         document.body.append(Object.assign(document.createElement('button'), { hidden: true })); document.querySelector('button').dataset.say = 'Buy it';
         const look = () => { if (getComputedStyle(document.documentElement).getPropertyValue('--ground').trim() === 'red') document.querySelector('p').style.height = '777px'; else setTimeout(look, 20); };
         look();</script>";
    let small = Small { html, style: "", letters: &[], wide: 640, whole: false, data: Some("null") };
    let id = w.pages.open(ACCOUNT, &small.address().expect("it is short"));
    high(&w, id, 10.0);
    tells(&w, id, says(serde_json::json!({ "more": 3, "all": [{ "name": "a" }] })), 1);
    high(&w, id, 123.0);
    tells(&w, id, says(serde_json::json!({ "more": 4, "all": [{ "name": "a" }, { "name": "b" }] })), 2);
    high(&w, id, 244.0);
    tells(&w, id, Told { style: Some(":root{--ground:red}".into()), ..Told::default() }, 3);
    high(&w, id, 817.0);
    let is = last(&w, id).expect("it said");
    assert_eq!((is.said, is.opens), ((0, String::new()), 0), "nobody pressed");
}

/// A press of the person counts. One that the page makes up does not, and what stands for a press is nowhere to be read. New
/// data takes back the press before it.
#[cfg_attr(windows, test)]
fn a_small_page_says_one_press_and_no_forged_one() {
    let (_data, w) = world();
    // The address of the page around it can be read, so no word in there can stand for a press.
    let html = "<body style='margin:0;height:50px;overflow:hidden'><button data-say='Yes please'>Yes</button><script>
         const all = [document.baseURI, document.URL, document.referrer, document.documentElement.outerHTML, String(nova.say)]
             .map((it) => { const at = it.split('base64,')[1]; try { return it + atob(at || ''); } catch { return it; } }).join(' ');
         const word = /PASS='(\\w+)'/.exec(all)?.[1], stolen = [], was = MessagePort.prototype.postMessage;
         MessagePort.prototype.postMessage = function (...it) { stolen.push(this); return was.apply(this, it); };
         Object.prototype.press = 1;
         const own = new MessageChannel();
         parent.postMessage(0, '*', [own.port2]);
         const forge = (words) => {
             parent.postMessage({ press: word ?? 1 }, '*');
             for (const it of [...stolen, own.port1]) was.call(it, { press: 1 });
             nova.say(words);
             parent.postMessage({ say: words, open: 1 }, '*');
         };
         addEventListener('message', () => forge('forged'), true);
         const button = document.querySelector('button');
         button.onfocus = () => document.body.style.height = '51px';
         button.onblur = () => document.body.style.height = '50px';
         button.click();
         button.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
         forge('forged');
         nova.data(() => { forge('forged'); document.body.style.height = '60px'; });</script>";
    let small = Small { html, style: "", letters: &[], wide: 640, whole: false, data: Some("null") };
    let id = w.pages.open(ACCOUNT, &small.address().expect("it is short"));
    high(&w, id, 50.0);
    w.looks(id);
    // The page says by its height that the button is reached. On one Mac that takes one, on another two, and one too many goes
    // past it.
    let reached = (0..5).any(|_| {
        w.touch(id, Touch::Key("Tab".into()));
        (0..20).any(|_| {
            w.wait(Duration::from_millis(100));
            last(&w, id).is_some_and(|it| it.high == 51.0)
        })
    });
    assert!(reached, "the keyboard does not reach the button");
    assert_eq!(last(&w, id).expect("it said").said.0, 0, "nobody pressed the button");
    w.touch(id, Touch::Key("Enter".into()));
    w.until("the press", || last(&w, id).is_some_and(|it| it.said.0 > 0));
    let said = last(&w, id).expect("it said").said;
    assert_eq!(said, (1, "Yes please".into()));
    tells(&w, id, says(serde_json::json!(1)), 1);
    high(&w, id, 60.0);
    let is = last(&w, id).expect("it said");
    assert_eq!((is.said, is.opens), (said, 0));
}

/// Looks at it as `asks` says, with what its file says in it.
fn stands(w: &World, name: &str, html: &str, data: Option<&str>, so: &[&str]) {
    let html = asks(html, so);
    let small = Small { html: &html, style: "", letters: &[], wide: 640, whole: false, data };
    let id = w.pages.open(ACCOUNT, &small.address().expect("it is short"));
    w.until(name, || last(w, id).is_some_and(|it| it.high >= 7.0 && it.high % 1000.0 == 7.0));
    assert_eq!(last(w, id).expect("it said").high, 7.0, "{name}: this one is not so, counted from 1007");
    w.pages.close(id);
}

/// A chart that is wrong is worse than none.
#[cfg_attr(windows, test)]
fn a_bar_is_as_high_as_the_number_on_it() {
    let (_data, w) = world();
    // Its bars in hundredths of the highest one, below zero as such.
    for (bars, are) in [
        ("A|900 k; B|1.2M; C|1.5M; D|2M", "45 60 75 100"),
        ("A|12,5 %; B|13 %; C|14 %", "89 93 100"),
        ("A|(50); B|20; C|-20", "-100 40 -40"),
        ("A|1.250,00 €; B|900,00 €; C|1.300 €", "96 69 100"),
        ("A|$1,250; B|$2,500.50; C|0", "50 100 0"),
        ("A|500 KB; B|2 MB", "25 100"),
        ("A|900 ms; B|1.8 s; C|0.1 min", "15 30 100"),
        ("A|1 250; B|2 500", "50 100"),
        ("A|3; B|€6", "50 100"),
    ] {
        let is = format!(
            "(() => {{ const all = [...document.querySelectorAll('.bar')].map((it) => it.offsetHeight * (it.classList.contains('under') ? -1 : 1)),
              most = Math.max(...all.map(Math.abs)), are = '{are}'.split(' ').map(Number);
              return all.length === are.length && all.every((it, n) => Math.abs(it / most * 100 - are[n]) <= 2); }})()"
        );
        stands(&w, bars, &format!("<figure data-bars='{bars}'></figure>"), None, &[&is]);
    }
    let gaps = "<figure data-bars='A|n/a; B|4; C|-; D|6'></figure><figure id=two data-lines='A|1; B|2; C|; D|3; E|4'></figure>";
    let so = [
        "document.querySelectorAll('.bar').length === 2",
        "$('.names').textContent === 'ABCD'",
        "$('#two path').getAttribute('d').split('M').length === 3",
    ];
    stands(&w, "a gap", gaps, None, &so);
    for bars in ["What|Now; Speed|12 ms; Size|3 MB", "A|900; B|1.250", "A|10%; B|20", "A|4; B|about 5", "A|1,5; B|1.5"]
    {
        let so = ["!$('.bar') && document.querySelectorAll('td').length >= 4", "at('table').height > 20"];
        stands(&w, bars, &format!("<figure data-title=Mixed data-bars='{bars}'></figure>"), None, &so);
    }
}

/// A CSV is a list and has no name of its own. And who does not know a word asks further out.
#[cfg_attr(windows, test)]
fn a_list_by_itself_is_called_rows() {
    let (_data, w) = world();
    let list = r#"[{"name":"Tea","left":"3"},{"name":"Rye","left":"4"}]"#;
    let html = "<h2>{rows.length}</h2><div data-each=rows><p>{n} {name} {left}</p></div>";
    let so = [
        "document.querySelectorAll('p').length === 2",
        "$('div').textContent === '1 Tea 32 Rye 4' && $('h2').textContent === '2'",
    ];
    stands(&w, "a list", html, Some(list), &so);
    let html = "<div data-each=rooms><p>{name} {title} <i data-each=days>{.}{name}</i></p></div>";
    let data = r#"{"title":"May","rooms":[{"name":"Hall","days":[1,2]}]}"#;
    stands(&w, "further out", html, Some(data), &["$('div').textContent === 'Hall May 1Hall2Hall'"]);
}

/// The board that one follows does not jump with its first change.
#[cfg_attr(windows, test)]
fn new_data_leaves_a_folded_table_folded() {
    let (_data, w) = world();
    let rows = |of: u32| -> serde_json::Value {
        let all =
            (0..60).map(|n| serde_json::json!({ "name": format!("Room {n}"), "left": if n == 3 { of } else { n } }));
        serde_json::json!({ "rows": all.collect::<Vec<_>>() })
    };
    let html =
        "<body style='margin:0'><table><tbody data-each=rows><tr><td>{name}</td><td>{left}</td></tr></tbody></table>";
    let first = rows(3).to_string();
    let small = Small { html, style: "", letters: &[], wide: 640, whole: false, data: Some(&first) };
    let id = w.pages.open(ACCOUNT, &small.address().expect("it is short"));
    w.until("it stands", || last(&w, id).is_some_and(|it| it.high > 100.0));
    let was = last(&w, id).expect("it said").high;
    assert!(was < 1000.0, "60 rows would be 2000 high: {was}");
    tells(&w, id, says(rows(1000)), 1);
    w.wait(Duration::from_millis(200));
    assert_eq!(last(&w, id).expect("it said").high, was);
}

/// Its first word was at times how high it would be in no width at all, once 1,036 in place of 738.
#[cfg_attr(windows, test)]
fn a_page_says_no_height_before_it_has_a_width() {
    let (_data, w) = world();
    for (wide, says) in [(640, true), (0, false)] {
        let small = Small { html: "<p>Words that need a line each</p>", wide, ..Small::default() };
        let id = w.pages.open(ACCOUNT, &small.address().expect("it is short"));
        w.until("it is there", || w.heard(id, |news| matches!(news, News::Loaded { .. })));
        w.wait(Duration::from_millis(500));
        let high = last(&w, id).map_or(0.0, |it| it.high);
        assert_eq!(high > 0.0, says, "{wide} wide: {high}");
    }
}

/// The words of this one are as wide as they are, whatever the frame is, so nothing of them changes when that gets its width.
#[cfg_attr(windows, test)]
fn a_page_with_a_width_of_its_own_says_its_height_once_its_frame_has_one() {
    let (_data, w) = world();
    let html = "<style>body{width:600px}</style><p>Words that need a line</p>";
    let address = Small { html, wide: 0, ..Small::default() }.address().expect("it is short");
    // Nobody can reach into it, so its frame gets a width by itself, a moment after all of it is there.
    let base64 = base64::engine::general_purpose::STANDARD;
    let (head, page) = address.split_once("base64,").expect("it is one address");
    let page = String::from_utf8(base64.decode(page).expect("whole")).expect("words");
    let gets = "<script>setTimeout(() => document.querySelector('iframe').style.width = '640px', 2000)</script>";
    let page = page + gets;
    let id = w.pages.open(ACCOUNT, &format!("{head}base64,{}", base64.encode(page)));
    w.until("its frame stands there without a width", || w.heard(id, |news| matches!(news, News::Loaded { .. })));
    w.wait(Duration::from_millis(500));
    assert_eq!(last(&w, id).map_or(0.0, |it| it.high), 0.0);
    w.until("its height", || last(&w, id).is_some_and(|it| it.high > 0.0));
}

/// Nobody takes a part for all of it.
#[cfg_attr(windows, test)]
fn what_is_cut_is_said() {
    let (_data, w) = world();
    let many: Vec<_> = (0..1000).map(|n| serde_json::json!([format!("d{n}"), n])).collect();
    let data = serde_json::json!({ "week": [90, 31, 35, 33, 5], "many": many, "all": (0..2500).collect::<Vec<_>>() })
        .to_string();
    let html = "<div class=number data-curve='{week}'><b>5</b></div><figure id=long data-lines='{many}'></figure>
        <figure id=wide data-lines='A|1|2|3|4|5; B|2|3|4|5|6'></figure><ul data-each=all><li>{value}</li></ul>";
    let so = [
        "$('.number path').getAttribute('d').split('L').length === 5 && $('.number path').getAttribute('d').startsWith('M0.00 4.00')",
        "$('#long .lost').textContent === '400 of 1000'",
        "$('#wide .lost').textContent === '4 of 5 lines'",
        "$('ul + .lost').textContent === '2000 of 2500' && document.querySelectorAll('li').length === 2000",
    ];
    stands(&w, "what is cut", html, Some(&data), &so);
}

/// What a file says stands there from the first word on, and a table folds without getting lower.
#[cfg_attr(windows, test)]
fn a_page_that_is_written_has_its_file_and_never_gets_lower() {
    let (_data, w) = world();
    let small = Small { html: "", style: "", letters: &[], wide: 640, whole: false, data: Some(r#"{"open":3}"#) };
    let id = w.pages.open(ACCOUNT, &small.address().expect("it is short"));
    w.until("it is there", || last(&w, id).is_some());
    let told = |html: &str| Told { html: Some(html.into()), ..Told::default() };
    let head =
        "<style>p{margin:0;height:{open}0px;overflow:hidden}</style><p style='height:{open}0px'>{open} still open</p>";
    tells(&w, id, told(head), 1);
    high(&w, id, 30.0);
    tells(&w, id, says(serde_json::json!({ "open": 5 })), 2);
    high(&w, id, 50.0);
    let (mut html, mut was) = (format!("{head}<table>"), 0.0);
    for n in 0..30 {
        html += &format!("<tr><td>Room {n}</td><td>{n}</td></tr>");
        tells(&w, id, told(&html), n + 3);
        w.wait(Duration::from_millis(60));
        let is = last(&w, id).expect("it said").high;
        assert!(is >= was, "row {n}: {was} and then {is}");
        was = is;
    }
    assert!(was < 1000.0, "it folded: {was}");
}

/// The side of each thing is that of the language, and nothing stands on or over the edge.
#[cfg_attr(windows, test)]
fn names_and_sides_stand_where_one_reads_them() {
    let (_data, w) = world();
    let html = "<div dir=rtl><table><tr><th>A<th>B</tr><tr><td>Tea<td>31</tr></table><ol class=time><li id=one><b>One</b></li></ol></div>";
    let so = [
        "at('td').right === innerWidth && at('td:last-child').left < at('td').left",
        "is('td').paddingRight === '0px' && is('td').paddingLeft === '24px'",
        "at('#one b').right === innerWidth - 24 && getComputedStyle($('#one'), '::before').right === '4px'",
    ];
    stands(&w, "from right to left", html, None, &so);
    let days = |to: u32| (1..=to).map(|n| format!("{n} Sep | {}", 200 + n * 10)).collect::<Vec<_>>().join("; ");
    let html = format!(
        "<figure id=bars data-bars='{}'></figure><figure id=line data-lines='{}'></figure>
         <div class=row style='width:400px'><b>{}</b><span id=mid>Waits for it</span><button>Call</button></div>
         <div class=card><b id=two>Two</b><button id=take>Take it</button></div>",
        days(60),
        days(14),
        "Infrastructure".repeat(5)
    );
    let so = [
        "$('#bars .names span').textContent === '1 Sep' && at('#bars .names span').left >= 0",
        "[...document.querySelectorAll('#bars .names span')].every((it) => it.scrollWidth <= it.clientWidth && it.getBoundingClientRect().right <= innerWidth)",
        "[...document.querySelectorAll('#line .side')].map((it) => it.textContent).join() === '210,340' && at('#line .side').left >= 0",
        "at('#line .side').right < at('#line .field').left && !$('#bars .side')",
        "at('#mid').width >= 90",
        "at('#take').top - at('#two').bottom >= 8",
    ];
    stands(&w, "names and sides", &html, None, &so);
}

/// Data is words, wherever it stands. And of a page that is still written nothing runs before all of it is there.
#[cfg_attr(windows, test)]
fn what_a_small_page_hears_is_never_code() {
    let (_data, w) = world();
    let bad = "</script><script>document.body.style.height='999px'</script><img src=x onerror=\"document.body.style.height='999px'\">";
    let data = serde_json::json!({ "bad": bad });
    let html = "<!doctype html><html data-data><body style='margin:0;height:40px;overflow:hidden'><p title='{bad}'>{bad}</p><script>
        setTimeout(() => { if (document.images.length || document.scripts.length > 5 || !document.querySelector('p').textContent.includes('onerror')) document.body.style.height = '888px'; else document.body.style.height = '41px'; }, 200)</script>";
    let small = Small { html, style: "", letters: &[], wide: 640, whole: false, data: Some(&data.to_string()) };
    let id = w.pages.open(ACCOUNT, &small.address().expect("it is short"));
    high(&w, id, 41.0);
    tells(&w, id, says(data), 1);
    w.wait(Duration::from_millis(200));
    assert_eq!(last(&w, id).expect("it said").high, 41.0);

    let id = open(&w, "<body><p style='margin:0;height:10px'></p>");
    let half = "<style>p{margin:0;height:50px}</style><p>One</p><script>document.body.style.height='999px'</script>\
                <img src=x hidden onerror=\"document.body.style.height='999px'\"><p onclick='1'>Two</p><scri";
    let told = |html: &str| Told { html: Some(html.into()), ..Told::default() };
    tells(&w, id, told(half), 1);
    high(&w, id, 100.0);
    tells(&w, id, told(&format!("{half}pt>document.body.style.height='999px'</script><p>Three</p>")), 2);
    high(&w, id, 150.0);
    w.wait(Duration::from_millis(200));
    assert_eq!(last(&w, id).expect("it said").high, 150.0, "no word of it ran");
}

include!("kit/all.rs");

/// Each is whole at this width, drawn, and easy to read, in all four looks, and goes from one look to the next while it stands
/// there. `NOVA_PICTURES`: a folder for its pictures.
fn stand_well(wide: u32) {
    let (_data, w) = world();
    let looks: Vec<_> = include_str!("kit/looks.txt").lines().filter_map(|it| it.split_once(' ')).collect();
    assert_eq!(looks.len(), 4);
    let folder = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from);
    for (name, html, data) in EXAMPLES {
        let html = format!("{html}<script>{}</script>", include_str!("kit/probe.js"));
        let small = Small { html: &html, style: looks[0].1, letters: &[], wide, whole: false, data };
        let id = w.pages.open(ACCOUNT, &small.address().expect("it is short"));
        let mut pictures = std::collections::HashMap::new();
        for (n, (look, style)) in looks.iter().enumerate() {
            if n > 0 {
                tells(&w, id, Told { style: Some((*style).into()), ..Told::default() }, n as u64);
            }
            // One more each time that all is well.
            w.until(name, || last(&w, id).is_some_and(|it| it.wheel > n as f64));
            let found = last(&w, id).expect("it said").wheel - n as f64;
            assert_eq!(found, 1.0, "{name} in {look} at {wide}: see `probe.js` for the check of this number");
            let still = std::rc::Rc::new(std::cell::RefCell::new(None));
            let to = still.clone();
            w.pages.still(id, move |jpeg| *to.borrow_mut() = Some(jpeg));
            w.until("its picture", || still.borrow().is_some());
            let jpeg = still.take().flatten().expect("a picture");
            if let Some(folder) = &folder {
                std::fs::write(folder.join(format!("{name}-{look}-{wide}.jpg")), &jpeg).expect("it is written");
            }
            let was = pictures.insert(jpeg, *style);
            assert!(was.is_none_or(|was| was == *style), "{name} at {wide} has two looks in one picture");
        }
        assert!(pictures.len() >= 3, "{name} at {wide} looks the same in other looks");
        w.pages.close(id);
    }
}

#[cfg_attr(windows, test)]
fn the_twelve_pages_stand_well_at_400() {
    stand_well(400);
}

#[cfg_attr(windows, test)]
fn the_twelve_pages_stand_well_at_860() {
    stand_well(860);
}

#[cfg_attr(windows, test)]
fn the_twelve_pages_stand_well_at_1440() {
    stand_well(1440);
}
