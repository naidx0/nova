//! How long an agent waits for each step of an errand in the shop of `pages/heavy.rs`. It measures and claims nothing:
//! `cargo nextest run -p nova-pages --test mac --run-ignored only --no-capture`, on Windows with `--test pages`

use std::time::{Duration, Instant};

use nova_pages::*;

use crate::world;
use crate::world::ACCOUNT;
#[cfg(target_os = "macos")]
use crate::world::{Data, Room, World, main_thread};

#[cfg(target_os = "macos")]
pub const ALL: &[(&str, fn())] = &[
    ("an_errand_step_by_step", errand),
    ("an_errand_with_and_without_a_kept_sign_in", errand_signed_in),
    ("ten_tabs_and_back", ten_tabs_and_back),
    ("by_hand_beside_the_bare_engine", by_hand),
    ("how_a_long_page_scrolls", how_a_long_page_scrolls),
    ("ten_errands_hidden_and_seen", hidden_and_seen),
    ("what_three_hidden_pages_cost", three_hidden),
    ("thirty_pages_of_one_agent", thirty),
    ("pictures_of_a_small_page", pictures_of_a_small_page),
    ("how_long_a_site_may_say_nothing", how_long_a_site_may_say_nothing),
];

/// Twenty tabs behind the one in front, of a site that never answers, and one in front that its own page sent there: when
/// each of them ends, and how. A test may last five minutes.
#[cfg(target_os = "macos")]
fn how_long_a_site_may_say_nothing() {
    let (_data, w) = world();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 500.0]);
    let front = w.open_as(Profile::Mine, "/thinks-again");
    w.pages.place(front, room.place());
    let began = Instant::now();
    w.js(&room, "setTimeout(() => location = '/mute?front', 100), 1");
    // A site gets six connections at once, and the first of them is for this one.
    w.wait(Duration::from_millis(500));
    let mut said = format!("{front:?} is the one in front\n");
    let mut left: Vec<_> = (0..20).map(|n| w.pages.open(Profile::Mine, &w.site.at(&format!("/mute?{n}")))).collect();
    left.push(front);
    while !left.is_empty() && began.elapsed() < Duration::from_secs(270) {
        w.wait(Duration::from_millis(200));
        left.retain(|page| {
            let news = w.news.borrow();
            let end = news.iter().find(|(id, n)| id == page && matches!(n, News::Failed(_) | News::Asleep(true)));
            if let Some((_, n)) = end {
                said += &format!("{page:?} after {:.0} s: {n:?}\n", began.elapsed().as_secs_f64());
            }
            end.is_none()
        });
    }
    said += &format!("{} of 21 still wait after {:.0} s\n", left.len(), began.elapsed().as_secs_f64());
    println!("{said}");
    // Of a test that is green the runner shows no words.
    if let Some(at) = std::env::var_os("NOVA_PICTURES") {
        std::fs::write(std::path::Path::new(&at).join("silent-sites.txt"), said).expect("written down");
    }
}

/// One call for each small thing, and a look after it: what an agent does when nothing tells it better.
#[cfg_attr(windows, test, ignore = "it only measures")]
fn errand() {
    let (_data, w) = world();
    let page = w.pages.open(ACCOUNT, "about:blank");
    w.wait(Duration::from_secs(1));
    let watched = std::env::var_os("SURF_FOLLOW").is_some();
    w.pages.follow(page, watched);
    let start = w.site.at("/heavy/start");
    let order = w.site.at("/heavy/order");
    let steps: Vec<(&str, String)> = vec![
        ("open the shop", format!("goto('{start}')")),
        ("cookie sheet", "press('Reject all')".into()),
        ("search", "type('Search the shop','anchor'); key('Enter')".into()),
        ("wait for results", "waitFor('Blue anchor')".into()),
        ("open a result", "press('Blue anchor 12 kg')".into()),
        ("read one thing", "return read('css=#price')".into()),
        ("scroll to words", "scroll('Delivery times')".into()),
        ("read all", "return read()".into()),
        ("go back", "back()".into()),
        ("to the order", format!("goto('{order}')")),
        ("one field", "type('Name','Ada')".into()),
        (
            "four fields",
            "type('Mail','ada@example.org'); type('Street','Quay 1'); type('Town','Oslo'); type('Phone','123')".into(),
        ),
        ("a list", "choose('Country','Norway')".into()),
        ("a list of its own", "choose('Delivery','Quick')".into()),
        ("send", "press('Send order')".into()),
        ("read the number", "return read('css=#number')".into()),
        ("a thing that is not there", "press('Nowhere')".into()),
    ];
    let (mut all, mut looks, mut letters) = (Duration::ZERO, Duration::ZERO, 0);
    println!("| step | ms | look ms | look letters | said |\n|---|---|---|---|---|");
    for (name, program) in steps {
        let began = Instant::now();
        let limit = Duration::from_secs(60);
        let slot = w.start(page, Want::Run { program, folder: None }, limit);
        w.until("an answer", || slot.borrow().is_some());
        let answer = slot.take().expect("an answer").1;
        let took = began.elapsed();
        let began = Instant::now();
        let slot = w.start(page, Want::Look { all: false, picture: false }, limit);
        w.until("an answer", || slot.borrow().is_some());
        let look = slot.take().expect("an answer").1;
        let looked = began.elapsed();
        all += took;
        looks += looked;
        letters += look.text.len() + answer.text.len();
        let said: String = answer.text.replace('\n', " ").chars().take(60).collect();
        println!(
            "| {name} | {} | {} | {} | {:?} {said} |",
            took.as_millis(),
            looked.as_millis(),
            look.text.len(),
            answer.end
        );
    }
    println!("all {} ms, looks {} ms, letters {letters}", all.as_millis(), looks.as_millis());
}

/// What a sign-in that is still there saves an agent: the same order, by somebody who is known and by somebody who is not.
/// A person who has to come and sign in is not counted, only what the agent does.
#[cfg(target_os = "macos")]
fn errand_signed_in() {
    let enters = "type('Name', 'ada'); type('Password', 'tiger-4711-ada'); press('Sign in'); waitFor('Over there')";
    for (says, known) in [("known", true), ("not known", false)] {
        let (_data, w) = world();
        let page = w.open("/me");
        let (home, form) = (w.site.at("/home"), w.site.at("/form"));
        let run = |program: String| Want::Run { program, folder: None };
        let does = |want: Want| {
            let slot = w.start(page, want, Duration::from_secs(60));
            w.until("an answer", || slot.borrow().is_some());
            slot.take().expect("an answer").1.text
        };
        if known {
            does(run(format!("goto('{}'); {enters}", w.site.at("/door"))));
        }
        let order = run(format!(
            "goto('{form}'); type('Name', 'Ada'); type('Mail', 'ada@example.org'); press('I agree'); press('Send'); return read('css=#number')"
        ));
        let mut all = vec![run(format!("goto('{home}'); return read('css=#who')"))];
        if !known {
            all.push(run(format!("goto('{}')", w.site.at("/door"))));
            all.push(Want::Look { all: false, picture: false });
            all.push(run(enters.into()));
        }
        all.push(order);
        let (began, calls, mut letters) = (Instant::now(), all.len(), 0);
        let mut last = String::new();
        for want in all {
            letters += if let Want::Run { program, .. } = &want { program.len() } else { 0 };
            last = does(want);
            letters += last.len();
        }
        assert!(last.contains("4711"), "{last}");
        println!("{says}: {calls} calls, {} ms, {letters} letters there and back", began.elapsed().as_millis());
    }
}

#[cfg(target_os = "macos")]
/// Ten heavy tabs of a person, all left alone for 20 seconds, and then gone back to: how long until each has its words and
/// draws, and what they hold meanwhile.
fn ten_tabs_and_back() {
    println!("only the last three stay, as without memory to spare");
    tabs(crate::world::full);
    println!("with memory to spare");
    tabs(crate::world::roomy);
}

#[cfg(target_os = "macos")]
fn tabs(memory: fn() -> Memory) {
    let (_data, w) = world();
    w.pages.has_memory(memory);
    w.draws();
    let room = Room::new(&w, [0.0, 0.0, 1000.0, 800.0]);
    let mut tabs = vec![];
    for n in 0..10 {
        let path = ["/heavy/start", "/heavy/results?q=a", "/heavy/order"][n % 3].replace("start", &format!("c{n}"));
        // It never says that all of it is there.
        let page = w.pages.open(Profile::Mine, &w.site.at(&path));
        w.pages.place(page, room.place());
        w.wait(Duration::from_millis(1500));
        let view = room.page().expect("the page in its room");
        // SAFETY: the engine's own way to say which program draws it.
        let program: i32 = unsafe { objc2::msg_send![&*view, _webProcessIdentifier] };
        w.pages.place(page, None);
        tabs.push((page, program));
    }
    let holds = |what: &str| {
        let ids: Vec<String> = tabs.iter().map(|(_, id)| id.to_string()).collect();
        let said = std::process::Command::new("ps").args(["-o", "rss=", "-p", &ids.join(",")]).output().expect("ps");
        let all: Vec<u64> =
            String::from_utf8_lossy(&said.stdout).split_whitespace().filter_map(|n| n.parse().ok()).collect();
        println!("{what}: {} programs, {} MB", all.len(), all.iter().sum::<u64>() / 1024);
    };
    holds("just left");
    w.wait(Duration::from_secs(20));
    holds("left for 20 s");
    println!("| tab | loaded again | ms until it draws |\n|---|---|---|");
    for (n, (page, _)) in tabs.iter().enumerate() {
        w.clear();
        let began = Instant::now();
        w.pages.place(*page, room.place());
        while room.page().is_none() {
            w.breathe();
        }
        // Its words are there, and it has drawn once.
        while w.js(&room, "document.querySelector('header') && (window.drew ?? (window.drew = false, requestAnimationFrame(() => window.drew = true), false))") != "true" {
            assert!(began.elapsed() < Duration::from_secs(20));
        }
        let took = began.elapsed();
        w.wait(Duration::from_millis(100));
        println!("| {n} | {} | {} |", w.heard(*page, |n| matches!(n, News::Loading)), took.as_millis());
        w.pages.place(*page, None);
    }
}

#[cfg(target_os = "macos")]
/// The person types and scrolls on a heavy page: in one of Nova's, and in the engine of the system with nothing around it.
/// In turns, so that whatever else runs here hits both.
fn by_hand() {
    use objc2::MainThreadOnly;
    use objc2_app_kit::NSEventModifierFlags;
    use objc2_foundation::{NSString, NSURL, NSURLRequest};
    use objc2_web_kit::{WKWebView, WKWebViewConfiguration, WKWebsiteDataStore};
    let data = Data::new();
    let w = World::with_keyboard(data.path());
    let main = main_thread();
    println!(
        "| round | whose | page | a letter until it is drawn, middle and longest ms | a picture while it scrolls, middle, 95th and longest ms | down |\n|---|---|---|---|---|---|"
    );
    for round in 0..3 {
        for path in ["/heavy/item", "/heavy/results?q=a"] {
            for ours in [true, false] {
                let room = Room::new(&w, [0.0, 0.0, 1000.0, 800.0]);
                let page = if ours {
                    let page = w.pages.open(Profile::Mine, &w.site.at(path));
                    w.pages.place(page, room.place());
                    Some(page)
                } else {
                    // SAFETY: made on the main thread, with a store that keeps nothing.
                    let view = unsafe {
                        let how = WKWebViewConfiguration::new(main);
                        how.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(main));
                        WKWebView::initWithFrame_configuration(WKWebView::alloc(main), room.0.bounds(), &how)
                    };
                    room.0.addSubview(&view);
                    let url = NSURL::URLWithString(&NSString::from_str(&w.site.at(path))).expect("an address");
                    // SAFETY: a live view on its own thread.
                    unsafe { view.loadRequest(&NSURLRequest::requestWithURL(&url)) };
                    None
                };
                w.wait(Duration::from_secs(2));
                w.window.makeFirstResponder(room.page().as_deref().map(|view| view.as_ref()));
                w.js(&room, "(window.sheet?.remove(), window.felt = [], window.gaps = [], document.querySelector('[name=q]').focus(), \
                     addEventListener('keydown', (e) => requestAnimationFrame(() => felt.push(performance.now() - e.timeStamp))), 1)");
                for _ in 0..40 {
                    w.key("a", 0, NSEventModifierFlags::empty());
                    w.wait(Duration::from_millis(50));
                }
                w.js(&room, "(document.activeElement.blur(), window.last = performance.now(), window.step = () => { const at = performance.now(); gaps.push(at - last); last = at; requestAnimationFrame(step) }, step(), 1)");
                for _ in 0..180 {
                    w.wheel(&room, (500.0, 500.0), -40);
                    w.wait(Duration::from_millis(10));
                }
                let of = |what: &str, parts: &str| {
                    w.js(&room, &format!("((all) => [{parts}].map((n) => (all[Math.min(all.length - 1, Math.floor(all.length * n))] ?? -1).toFixed(1)).join(' / ') + ' n' + all.length)([...{what}].sort((a, b) => a - b))"))
                };
                let (felt, gaps) = (of("felt", "0.5, 1"), of("gaps.slice(2)", "0.5, 0.95, 1"));
                println!(
                    "| {round} | {} | {path} | {felt} | {gaps} | {} |",
                    if ours { "Nova" } else { "bare" },
                    w.js(&room, "Math.round(scrollY)")
                );
                match page {
                    Some(page) => w.pages.close(page),
                    None => room.0.subviews().iter().for_each(|view| view.removeFromSuperview()),
                }
                room.0.removeFromSuperview();
            }
        }
    }
}

#[cfg(target_os = "macos")]
/// Up through a long talk on the web, with a wheel and with a touchpad: in Nova's page, in a bare one of the same engine, and
/// in a bare one that is told to hold its place. What it finds also goes into the folder `NOVA_PICTURES`.
fn how_a_long_page_scrolls() {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{ClassType, MainThreadOnly};
    use objc2_foundation::{NSArray, NSBundle, NSString, NSURL, NSURLRequest};
    use objc2_web_kit::{WKPreferences, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore};
    let data = Data::new();
    let w = World::with_keyboard(data.path());
    let (main, mut all) = (main_thread(), String::new());
    // SAFETY: a class of the engine's.
    let version = unsafe { NSBundle::bundleForClass(WKWebView::class()) }.infoDictionary();
    let version =
        version.and_then(|it| it.objectForKey(&NSString::from_str("CFBundleVersion"))?.downcast::<NSString>().ok());
    all.push_str(&format!("WebKit {}\n", version.map(|it| it.to_string()).unwrap_or_default()));
    for path in ["/chat?still&alone", "/chat?alone", "/chat?alone&itself"] {
        for (hand, by, every, many) in [("wheel", 100, 100, 50), ("two fingers", 12, 8, 500)] {
            for whose in ["Nova", "bare", "held"] {
                let room = Room::new(&w, [0.0, 0.0, 1000.0, 800.0]);
                let page = if whose == "Nova" {
                    let page = w.pages.open(Profile::Mine, &w.site.at(path));
                    w.pages.place(page, room.place());
                    Some(page)
                } else {
                    // SAFETY: made on the main thread, with a store that keeps nothing. The engine says what it knows.
                    let view = unsafe {
                        let how = WKWebViewConfiguration::new(main);
                        how.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(main));
                        let features: Retained<NSArray<AnyObject>> =
                            objc2::msg_send![WKPreferences::class(), _features];
                        for it in features.iter().filter(|_| whose == "held") {
                            let name: Retained<NSString> = objc2::msg_send![&*it, key];
                            if name.to_string().contains("ScrollAnchoring") {
                                let on: bool = objc2::msg_send![&*it, defaultValue];
                                all.push_str(&format!("{name}, by itself {on}\n"));
                                let _: () = objc2::msg_send![&*how.preferences(), _setEnabled: true, forFeature: &*it];
                            }
                        }
                        WKWebView::initWithFrame_configuration(WKWebView::alloc(main), room.0.bounds(), &how)
                    };
                    room.0.addSubview(&view);
                    let url = NSURL::URLWithString(&NSString::from_str(&w.site.at(path))).expect("an address");
                    // SAFETY: a live view on its own thread.
                    unsafe { view.loadRequest(&NSURLRequest::requestWithURL(&url)) };
                    None
                };
                w.wait(Duration::from_secs(4));
                w.js(&room, "(begins(), 1)");
                let begins = Instant::now();
                for n in 0..many {
                    w.wait((begins + Duration::from_millis(n * every)).saturating_duration_since(Instant::now()));
                    // Ten strokes, as one goes up through a talk.
                    let phase = match n % 50 {
                        _ if hand == "wheel" => 0,
                        0 => 1,
                        49 => 4,
                        _ => 2,
                    };
                    w.wheel_in(&room, (500.0, 400.0), by, phase);
                }
                w.wait(Duration::from_millis(500));
                let knows = w.js(&room, "CSS.supports('overflow-anchor', 'auto')");
                all.push_str(&format!("{hand}, {whose}, {path}, knows {knows}: {}\n", w.js(&room, "ends()")));
                match page {
                    Some(page) => w.pages.close(page),
                    None => room.0.subviews().iter().for_each(|view| view.removeFromSuperview()),
                }
                room.0.removeFromSuperview();
            }
        }
    }
    println!("{all}");
    if let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) {
        std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(folder.join("scrolls.txt"), all))
            .expect("a file");
    }
}

#[cfg(target_os = "macos")]
/// The same errand on a page that nobody sees, on one beside a talk, and on one that goes from one to the other in the
/// middle. In turns.
fn hidden_and_seen() {
    let (_data, w) = world();
    w.draws();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 800.0]);
    let (start, order) = (w.site.at("/heavy/start"), w.site.at("/heavy/order"));
    let steps = [
        format!("goto('{start}')"),
        "press('Reject all')".into(),
        "type('Search the shop','anchor'); key('Enter'); waitFor('Blue anchor')".into(),
        "press('Blue anchor 12 kg')".into(),
        "return read('css=#price')".into(),
        "scroll('Delivery times'); return read()".into(),
        format!("goto('{order}')"),
        "type('Name','Ada'); type('Mail','ada@example.org'); type('Street','Quay 1'); type('Town','Oslo'); type('Phone','123')".into(),
        "choose('Country','Norway'); choose('Delivery','Quick')".into(),
        "press('Send order'); return read('css=#number')".into(),
    ];
    let mut all = [vec![], vec![], vec![]];
    for round in 0..30 {
        // `SURF_MOVES=1`: only those that go from one to the other.
        let how = if std::env::var_os("SURF_MOVES").is_some() { 2 } else { [0, 1, 2, 2, 1, 0][round % 6] };
        let page = w.open("/count");
        let seat = |seen: bool| w.pages.place(page, if seen { room.place() } else { None });
        seat(how == 1);
        let (began, mut good, mut last) = (Instant::now(), 0, String::new());
        for (n, step) in steps.iter().enumerate() {
            if how == 2 {
                seat(n % 2 == 1);
            }
            let at = Instant::now();
            let slot = w.start(page, Want::Run { program: step.clone(), folder: None }, Duration::from_secs(30));
            w.until("an answer", || slot.borrow().is_some());
            let answer = slot.take().expect("an answer").1;
            good += usize::from(answer.end == End::Done);
            // The sheet about cookies comes only once.
            if answer.end != End::Done && n != 1 {
                println!(
                    "round {round}, way {how}, step {n} after {} ms: {:?} {}",
                    at.elapsed().as_millis(),
                    answer.end,
                    answer.text
                );
            }
            last = answer.text;
        }
        all[how].push((began.elapsed().as_millis(), good, last.lines().next().unwrap_or_default().to_owned()));
        w.pages.close(page);
    }
    for (name, mut them) in
        ["hidden", "seen", "from one to the other"].into_iter().zip(all).filter(|it| !it.1.is_empty())
    {
        them.sort();
        let ends: std::collections::BTreeSet<_> = them.iter().map(|it| (it.1, it.2.clone())).collect();
        println!(
            "{name}: {} errands, middle {} ms, {} to {}; steps that were done and what came last: {ends:?}",
            them.len(),
            them[them.len() / 2].0,
            them[0].0,
            them[them.len() - 1].0
        );
    }
}

#[cfg(target_os = "macos")]
/// Processor time and memory of pages that agents have, in ten seconds in which these only think.
fn three_hidden() {
    let (_data, w) = world();
    w.draws();
    let programs = |room: &Room| {
        let view = room.page().expect("the page in its room");
        // SAFETY: the engine's own way to say which program draws it, and which one puts all pictures together.
        let (web, gpu): (i32, i32) = unsafe {
            (objc2::msg_send![&*view, _webProcessIdentifier], objc2::msg_send![&*view, _gpuProcessIdentifier])
        };
        (web, gpu)
    };
    let used = |ids: &[i32]| -> (f64, u64) {
        let ids: Vec<_> = ids.iter().map(i32::to_string).collect();
        let said =
            std::process::Command::new("ps").args(["-o", "time=,rss=", "-p", &ids.join(",")]).output().expect("ps");
        String::from_utf8_lossy(&said.stdout).lines().fold((0.0, 0), |(time, size), line| {
            let mut parts = line.split_whitespace();
            let (at, held) = (parts.next().expect("a time"), parts.next().expect("a size"));
            let at = at.split(':').fold(0.0, |all, part| all * 60.0 + part.parse::<f64>().expect("a number"));
            (time + at, size + held.parse::<u64>().expect("a size") / 1024)
        })
    };
    for path in ["/count", "/heavy/results?q=a"] {
        for (name, many, seen, looks) in [
            ("one seen", 1, true, false),
            ("three hidden", 3, false, false),
            ("three hidden, a small picture a second", 3, false, true),
        ] {
            let room = Room::new(&w, [0.0, 0.0, 700.0, 800.0]);
            let (mut pages, mut webs, mut gpus) = (vec![], vec![], vec![std::process::id() as i32]);
            for _ in 0..many {
                let page = w.pages.open(ACCOUNT, &w.site.at(path));
                w.pages.place(page, room.place());
                w.wait(Duration::from_millis(1500));
                w.does(page, "look()");
                let (web, gpu) = programs(&room);
                webs.push(web);
                gpus = vec![std::process::id() as i32, gpu];
                w.pages.place(page, if seen { room.place() } else { None });
                pages.push(page);
            }
            w.wait(Duration::from_secs(3));
            let before = (used(&webs), used(&gpus));
            let got = std::rc::Rc::new(std::cell::RefCell::new(vec![]));
            for _ in 0..10 {
                for page in pages.iter().filter(|_| looks) {
                    let to = got.clone();
                    w.pages.glance(*page, 128, move |it| to.borrow_mut().push(it.map_or(0, |it| it.len())));
                }
                w.wait(Duration::from_secs(1));
            }
            let after = (used(&webs), used(&gpus));
            println!(
                "{path}, {name}: pages {:.1} percent of a core and {} MB, this program and what draws {:.1} percent and {} MB, pictures {:?}",
                (after.0.0 - before.0.0) * 10.0,
                after.0.1,
                (after.1.0 - before.1.0) * 10.0,
                after.1.1,
                got.borrow().iter().take(3).collect::<Vec<_>>()
            );
            pages.iter().for_each(|page| w.pages.close(*page));
            room.0.removeFromSuperview();
        }
    }
}

#[cfg(target_os = "macos")]
/// What a program has in memory, as the Activity Monitor counts it. None: it is gone.
pub fn weighs(id: i32) -> Option<u64> {
    // SAFETY: plain numbers, which live until the call returns.
    unsafe {
        let mut takes: libc::rusage_info_v2 = std::mem::zeroed();
        let told = libc::proc_pid_rusage(id, libc::RUSAGE_INFO_V2, (&raw mut takes).cast()) == 0;
        told.then_some(takes.ri_phys_footprint >> 20)
    }
}

#[cfg(target_os = "macos")]
/// An agent reads thirty pages in one turn and then thinks for a while.
fn thirty() {
    let (_data, w) = world();
    // Else it depends on what else runs here.
    let little = std::env::var_os("SURF_NO_ROOM").is_some();
    w.pages.has_memory(if little { crate::world::full } else { crate::world::roomy });
    w.draws();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 800.0]);
    let mut pages = vec![];
    let me = std::process::id() as i32;
    println!("this program alone: {:?} MB", weighs(me));
    for n in 0..30 {
        let path = ["/heavy/start", "/heavy/results?q=a", "/heavy/order"][n % 3].replace("start", &format!("c{n}"));
        let page = w.pages.open(ACCOUNT, &w.site.at(&path));
        w.pages.place(page, room.place());
        w.until("the page in its room", || room.page().is_some());
        w.does(page, "return read('css=header')");
        let view = room.page().expect("the page in its room");
        // SAFETY: the engine's own way to say which program draws it.
        let program: i32 = unsafe { objc2::msg_send![&*view, _webProcessIdentifier] };
        w.pages.place(page, None);
        pages.push((page, program));
    }
    let slept = |page| {
        w.news.borrow().iter().rev().find_map(|(id, n)| match n {
            News::Asleep(on) if *id == page => Some(*on),
            _ => None,
        }) == Some(true)
    };
    let stands = |when: &str| {
        let here: Vec<_> = pages.iter().filter_map(|(page, id)| Some((*page, weighs(*id)?))).collect();
        let asleep = here.iter().filter(|it| slept(it.0)).count();
        println!(
            "{when}: {} awake, {asleep} asleep, {} away, {} MB in pages, {:?} MB in this program",
            here.len() - asleep,
            pages.len() - here.len(),
            here.iter().map(|it| it.1).sum::<u64>(),
            weighs(me),
        );
    };
    stands("just read");
    for _ in 0..4 {
        w.wait(Duration::from_secs(30));
        stands("30 s later");
    }
    for (name, wanted) in [("away", false), ("asleep", true)] {
        let them = pages.iter().filter(|(page, id)| slept(*page) && weighs(*id).is_some() == wanted);
        let them: Vec<_> = them.copied().take(5).collect();
        let mut took: Vec<_> = them
            .iter()
            .map(|(page, _)| {
                let began = Instant::now();
                w.does(*page, "return read('css=header')");
                began.elapsed().as_millis()
            })
            .collect();
        took.sort();
        println!("one that was {name}, ms until the agent has read it: {took:?}");
    }
    let (page, _) = pages[29];
    let began = Instant::now();
    w.does(page, "return read('css=header')");
    println!("one that was awake: {} ms", began.elapsed().as_millis());
}

/// One as an agent would write it, and nothing in it says how a button or a letter looks. `NOVA_PICTURES=<folder>`
#[cfg(target_os = "macos")]
fn pictures_of_a_small_page() {
    const PAGE: &str = "<style>.top{display:flex;gap:32px;align-items:end;margin-bottom:14px}.top b{font:500 25px/32px Geist;display:block}
label{display:block;color:var(--quiet);margin-top:12px}input{width:100%}svg{width:100%;height:150px;display:block}button{margin-top:14px}</style>
<div class=top><div>After <span id=n></span> years<b id=sum></b></div><div>Paid in<b id=paid></b></div></div>
<svg viewBox='0 0 100 100' preserveAspectRatio=none><path id=line fill=none stroke='var(--blue)' stroke-width=2 vector-effect=non-scaling-stroke /><path id=flat fill=none stroke='var(--quiet)' stroke-width=2 vector-effect=non-scaling-stroke /></svg>
<label>A month<input id=month type=range min=50 max=1000 step=50 value=300></label>
<label>Years<input id=years type=range min=1 max=30 value=15></label>
<button onclick='nova.say(`Plan with ${month.value} a month for ${years.value} years`)'>Plan with this</button>
<script>function draw(){let v=0,p=[],m=+month.value,y=+years.value;for(let i=0;i<=y*12;i++){p.push(v);v=v*1.004+m}
const top=v,x=(i)=>i/(p.length-1)*100;n.textContent=y;sum.textContent='€'+Math.round(v).toLocaleString('en');paid.textContent='€'+(m*y*12).toLocaleString('en');
line.setAttribute('d','M'+p.map((v,i)=>x(i)+' '+(98-v/top*94)).join('L'));flat.setAttribute('d','M0 98L100 '+(98-m*y*12/top*94))}
oninput=draw;draw()</script>";
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    let letters = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/fonts/Geist.woff2")).expect("Geist");
    let (_data, w) = world();
    let names = ":root{--ground:#111;--words:#f5f5f5;--quiet:#a6a6a6;--tile:#1e1e1e;--chosen:#2e2e2e;--blue:#6ea4ff}";
    let id = w.pages.open(ACCOUNT, &shut_in(PAGE, names, &letters, 720).expect("it is short"));
    w.until("it is there", || w.heard(id, |n| matches!(n, News::Loaded { .. })));
    w.wait(Duration::from_millis(500));
    let came: std::rc::Rc<std::cell::RefCell<Option<Vec<u8>>>> = std::rc::Rc::default();
    let into = came.clone();
    w.pages.still(id, move |bytes| *into.borrow_mut() = bytes);
    w.until("its picture", || came.borrow().is_some());
    std::fs::write(folder.join("small-page.jpg"), came.take().expect("a picture")).expect("a file");
}
