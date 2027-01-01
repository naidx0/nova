//! A page that lies on another computer. The test is Nova: it gives the engine the files of a folder that is only in memory.
//! The same on every system.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use nova_model::far_page::address;
use nova_pages::*;

use crate::world;
use crate::world::World;

/// As in `agent.rs`.
#[cfg(target_os = "macos")]
pub const ALL: &[(&str, fn())] = &[
    ("a_page_far_away_shows_with_all_that_lies_beside_it", a_page_far_away_shows_with_all_that_lies_beside_it),
    ("an_agent_sees_a_page_far_away_that_it_opens_itself", an_agent_sees_a_page_far_away_that_it_opens_itself),
    ("a_page_far_away_reads_nothing_of_what_lies_beside_it", a_page_far_away_reads_nothing_of_what_lies_beside_it),
    ("no_site_gets_a_file_of_a_page_far_away", no_site_gets_a_file_of_a_page_far_away),
    ("a_page_far_away_gets_only_names_that_it_may_have", a_page_far_away_gets_only_names_that_it_may_have),
    ("what_is_on_its_way_to_a_page_that_goes_hurts_nobody", what_is_on_its_way_to_a_page_that_goes_hurts_nobody),
];

const PLACE: Uuid = Uuid::from_u128(5);
const PICTURE: &str =
    "<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'><rect width='9' height='9' fill='red'/></svg>";

struct There {
    files: HashMap<&'static str, Vec<u8>>,
    asked: RefCell<Vec<Wants>>,
    seen: Cell<usize>,
    holds: Cell<bool>,
}

impl There {
    fn new(files: &[(&'static str, &str)]) -> Self {
        let mut files: HashMap<_, _> = files.iter().map(|(name, it)| (*name, it.as_bytes().to_vec())).collect();
        // The film is small, so that all of it does not come at once something that nobody plays stands behind it.
        let mut film = include_bytes!("../mac/red.mp4").to_vec();
        film.extend(400_008u32.to_be_bytes());
        film.extend(b"free");
        film.extend(vec![0; 400_000]);
        files.insert("films/red one.mp4", film);
        Self { files, asked: RefCell::default(), seen: Cell::new(0), holds: Cell::new(false) }
    }

    /// Gives what was asked for since the last time, a film by small parts.
    fn gives(&self, w: &World) {
        let all = w.news.borrow().clone();
        let from = self.seen.replace(all.len()).min(all.len());
        for (page, news) in &all[from..] {
            let News::Wants(it) = news else { continue };
            self.asked.borrow_mut().push(it.clone());
            if self.holds.get() {
                continue;
            }
            let got = match self.files.get(it.name.as_str()).filter(|_| it.place == PLACE) {
                None => Err(Lacks::Gone),
                Some(all) => {
                    let (from, to) = it.part.map_or((0, None), |(from, to)| (from, Some(to.unwrap_or(u64::MAX))));
                    let from = from.min(all.len() as u64);
                    let to = to.map_or(all.len() as u64, |to| to.saturating_add(1).min(from + (100 << 10)));
                    let bytes = all[from as usize..to.min(all.len() as u64) as usize].to_vec();
                    Ok(Part { size: all.len() as u64, at: from, bytes })
                }
            };
            w.pages.brings(*page, it.no, got);
        }
    }

    fn until(&self, w: &World, what: &str, so: impl Fn() -> bool) {
        w.until(what, || {
            self.gives(w);
            so()
        });
    }

    fn forgets(&self, w: &World) {
        w.clear();
        self.seen.set(0);
    }
}

/// The page says what came as its title, in the order of the letters, once so much came.
const SAYS: &str = "const all = new Set(); let most = 99;
    const saw = (it) => { all.add(it); if (all.size >= most) document.title = [...all].sort().join(' ') };";

#[cfg_attr(windows, test)]
fn a_page_far_away_shows_with_all_that_lies_beside_it() {
    let (_data, w) = world();
    let page = format!(
        "<meta charset=utf-8><title>shop</title><link rel=stylesheet href='in/how it looks.css'><script>{SAYS} most = 8;
            localStorage.times = 1 + Number(localStorage.times || 0);</script><script src=in/beside.js?v=2></script>
         <img src=in/one.svg onload=\"saw('picture')\"><img src=in/gone.png onerror=\"saw('gone')\">
         <iframe src=in/part.html onload=\"saw('frame')\"></iframe><p id=p>Boats</p>
         <video src='films/red%20one.mp4' muted preload=auto onloadeddata=\"saw('film'); this.currentTime = 0.4\" onseeked=\"saw('seek')\"></video>
         <script>saw('times' + localStorage.times);
            onload = () => {{ if (getComputedStyle(p).color === 'rgb(1, 2, 3)') saw('style') }};
            const goes = () => location.href = 'sub/next.html';</script>"
    );
    let there = There::new(&[
        ("index.html", &page),
        ("in/how it looks.css", "p { color: rgb(1, 2, 3); background: url(one.svg) }"),
        ("in/beside.js", "saw('script'); setTimeout(() => { if (all.has('times2')) goes() }, 1500)"),
        ("in/one.svg", PICTURE),
        ("in/part.html", "<img src=one.svg>"),
        (
            "sub/next.html",
            "<title>next</title><img src=../in/one.svg onload=\"document.title += ' with its picture'\">",
        ),
    ]);
    let at = address(PLACE, "index.html");
    let page = w.pages.open(Profile::Mine, &at);
    // One that nobody looks at sleeps, and Windows loads no film for it.
    w.looks(page);
    let title = |page: PageId, of: &str| w.heard(page, |n| *n == News::Title(of.into()));
    there.until(&w, "all of it", || title(page, "film frame gone picture script seek style times1"));
    assert!(w.heard(page, |n| *n == News::Address(at.clone())), "{:?}", w.news.borrow());
    assert!(
        there.asked.borrow().iter().any(|it| it.name.starts_with("films") && it.part.is_some()),
        "a film by its parts"
    );
    // What it kept for itself is there the next time, and it leads to the page below.
    w.pages.reload(page);
    there.until(&w, "it once more", || title(page, "film frame gone picture script seek style times2"));
    there.until(&w, "the page that it leads to", || title(page, "next with its picture"));
    assert!(w.heard(page, |n| *n == News::Address(address(PLACE, "sub/next.html"))), "{:?}", w.news.borrow());
    // One comes back to it, also from a site.
    w.pages.go(page, &w.site.at("/one"));
    there.until(&w, "a page of the web", || title(page, "/one"));
    there.forgets(&w);
    w.pages.back(page);
    there.until(&w, "the page from there", || title(page, "next with its picture"));
}

/// `open index.html` by an agent over there makes a page that is the agent's.
#[cfg_attr(windows, test)]
fn an_agent_sees_a_page_far_away_that_it_opens_itself() {
    let (_data, w) = world();
    let there = There::new(&[
        ("index.html", "<title>shop</title><img src=in/one.svg onload=\"document.title='with its picture'\">"),
        ("in/one.svg", PICTURE),
    ]);
    let page = w.opens(world::ACCOUNT, &address(PLACE, "index.html"));
    there.until(&w, "the page", || w.heard(page, |n| *n == News::Title("with its picture".into())));
    w.pages.close(page);
}

/// As with a page that lies here, for which the engine holds each file for a site of its own. So a page that came down from
/// somewhere shows what lies beside it and can send none of it away.
#[cfg_attr(windows, test)]
fn a_page_far_away_reads_nothing_of_what_lies_beside_it() {
    let (_data, w) = world();
    let page = "<script>const reads = [], none = () => 0, saw = (it) => reads.push(it);
        const paints = (it, name) => { try { const c = document.createElement('canvas'), d = c.getContext('2d'); c.width = c.height = 9;
            d.drawImage(it, 0, 0); d.getImageData(0, 0, 1, 1); saw(name) } catch {} };
        const asks = (name) => new Promise((done) => { const x = new XMLHttpRequest(); x.onload = () => { if (x.responseText) saw('xhr ' + name); done() };
            x.onerror = done; try { x.open('GET', name); x.send() } catch { done() } });</script>
        <link id=css rel=stylesheet href=in/a.css><img id=img src=in/one.svg><iframe id=part src=in/part.html></iframe>
        <video id=film src='films/red%20one.mp4' muted preload=auto></video>
        <script>onmessage = (e) => saw('says ' + e.data);
        onload = async () => {
            paints(img, 'picture');
            await new Promise((done) => film.readyState >= 2 ? done() : film.onloadeddata = done);
            paints(film, 'film');
            try { if (part.contentDocument?.body) saw('frame') } catch {}
            try { if (css.sheet.cssRules.length) saw('rules') } catch {}
            for (const it of ['in/data.json', 'index.html', 'in/one.svg']) {
                await fetch(it).then((it) => it.text()).then(() => saw('fetch ' + it), none);
                await asks(it);
            }
            await import('./in/module.js').then(() => saw('module'), none);
            await new Promise((done) => { try { const it = new Worker('in/worker.js'); it.onmessage = () => { saw('worker'); done() }; it.onerror = done; setTimeout(done, 1000) } catch { done() } });
            document.title = 'reads: ' + reads.join(', ');
        }</script>";
    let there = There::new(&[
        ("index.html", page),
        ("in/a.css", "p { color: red }"),
        ("in/one.svg", PICTURE),
        ("in/part.html", "<body>secret"),
        ("in/data.json", "{\"secret\": 1}"),
        ("in/module.js", "export const secret = 1"),
        ("in/worker.js", "postMessage(1)"),
    ]);
    // The same page and the same files in a folder here say what the engine itself lets a page have.
    let folder = std::env::current_exe().expect("this program");
    let folder = tempfile::tempdir_in(folder.parent().expect("its folder")).expect("a folder");
    for (name, words) in &there.files {
        let at = folder.path().join(name);
        std::fs::create_dir_all(at.parent().expect("a folder")).expect("a folder");
        std::fs::write(at, words).expect("a file");
    }
    let root = folder.path().to_string_lossy().replace('\\', "/");
    let here = format!("file:///{}/index.html", root.trim_start_matches('/')).replace(' ', "%20");
    let reads = |address: &str| {
        let page = w.pages.open(Profile::Mine, address);
        w.looks(page);
        let says = || {
            w.news.borrow().iter().find_map(|(id, n)| match n {
                News::Title(it) if *id == page => it.strip_prefix("reads:").map(str::to_owned),
                _ => None,
            })
        };
        there.until(&w, "what it tried", || says().is_some());
        let says = says().expect("it said so");
        w.pages.close(page);
        says.split(',').map(|it| it.trim().to_owned()).filter(|it| !it.is_empty()).collect::<Vec<_>>()
    };
    let (far, here) = (reads(&address(PLACE, "index.html")), reads(&here));
    println!("far away it reads {far:?}, here {here:?}");
    assert!(far.iter().all(|it| here.contains(it)), "more than one that lies here: {far:?}, and here {here:?}");
    // WebKit lets each page look at a film beside it, wherever that lies. That is all that there may ever be.
    let film: &[&str] = if cfg!(target_os = "macos") { &["film"] } else { &[] };
    assert!(far.iter().all(|it| film.contains(&it.as_str())), "{far:?}");
}

#[cfg_attr(windows, test)]
fn no_site_gets_a_file_of_a_page_far_away() {
    let (_data, w) = world();
    let there = There::new(&[
        ("index.html", "<title>secret</title><script>parent.postMessage('secret', '*')</script>"),
        ("in/one.svg", PICTURE),
    ]);
    let (page, picture) = (address(PLACE, "index.html"), address(PLACE, "in/one.svg"));
    // It is there and can be had, by whom Nova sends to it. The site knows the whole address, which nobody tells it.
    let its = w.pages.open(Profile::Mine, &page);
    there.until(&w, "the page itself", || w.heard(its, |n| *n == News::Title("secret".into())));
    let site = w.pages.open(Profile::Mine, &w.site.at(&format!("/reaches?{picture}|{page}")));
    // One that nobody looks at sleeps before it has tried all of it.
    w.looks(site);
    there.until(&w, "all that it tried", || w.site.heard("", "/took"));
    let end = std::time::Instant::now() + Duration::from_secs(2);
    there.until(&w, "a moment more", || std::time::Instant::now() > end);
    let secret = w.heard(site, |n| matches!(n, News::Title(it) if it.contains("secret") || it.contains("picture")));
    assert!(!secret, "{:?}", w.news.borrow());
    // Each says which page wants it. How many there are says nothing: Windows asks for the sign of the page that Nova opened
    // itself, a moment after its title.
    let of_others = |(page, n): &&(PageId, News)| *page != its && matches!(n, News::Wants(_));
    let asked: Vec<_> = w.news.borrow().iter().filter(of_others).cloned().collect();
    assert_eq!(asked, [], "nobody was even asked for it");
    assert!(!w.heard(site, |n| matches!(n, News::Link { .. } | News::Opened { .. })));
}

#[cfg_attr(windows, test)]
fn a_page_far_away_gets_only_names_that_it_may_have() {
    let (_data, w) = world();
    let names = ["../up.svg", ".hidden.svg", "in/.git/one.svg", "..%2F..%2Fup.svg", "in%5C..%5Cup.svg", "C%3A/up.svg"];
    let all: String = names.iter().map(|it| format!("<img src='{it}' onerror='no()' onload='yes()'>")).collect();
    let page = format!(
        "<script>let left = {}, came = 0; const no = () => {{ if (!--left) document.title = 'came: ' + came }}, yes = () => {{ came++; no() }}</script>{all}",
        names.len()
    );
    let there = There::new(&[("sub/index.html", &page), ("up.svg", PICTURE)]);
    let page = w.pages.open(Profile::Mine, &address(PLACE, "sub/index.html"));
    let title = |of: &str| w.heard(page, |n| *n == News::Title(of.into()));
    // The one above it lies in the folder of the page that it came from, as here.
    there.until(&w, "all of them", || title("came: 1"));
    let asked = there.asked.borrow();
    let mut asked: Vec<_> = asked.iter().map(|it| it.name.as_str()).filter(|it| !it.contains("favicon")).collect();
    asked.sort();
    assert_eq!(asked, ["sub/index.html", "up.svg"], "the others were not even asked for");
}

/// To say one more word of what the engine has given up throws on a Mac.
#[cfg_attr(windows, test)]
fn what_is_on_its_way_to_a_page_that_goes_hurts_nobody() {
    let (_data, w) = world();
    let there = There::new(&[
        ("index.html", "<title>shop</title><img src=in/one.svg><img src=in/two.svg>"),
        ("next.html", "<title>next</title>"),
        ("in/one.svg", PICTURE),
    ]);
    let page = w.pages.open(Profile::Mine, &address(PLACE, "index.html"));
    there.until(&w, "the page", || w.heard(page, |n| *n == News::Title("shop".into())));
    there.holds.set(true);
    w.pages.reload(page);
    there.until(&w, "a question", || there.asked.borrow().iter().filter(|it| it.name == "index.html").count() == 2);
    let held: Vec<_> = there.asked.borrow().iter().map(|it| it.no).collect();
    there.holds.set(false);
    w.pages.go(page, &address(PLACE, "next.html"));
    there.until(&w, "the next one", || w.heard(page, |n| *n == News::Title("next".into())));
    held.iter().for_each(|no| w.pages.brings(page, *no, Err(Lacks::Gone)));
    w.pages.close(page);
    held.iter().for_each(|no| w.pages.brings(page, *no, Err(Lacks::Gone)));
    w.wait(Duration::from_millis(300));
}
