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
    ("how_a_long_page_scrolls", how_a_long_page_scrolls),
];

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
/// Up through a long talk on the web, with a wheel and with a touchpad: in a bare page of the engine and
/// in one that is told to hold its place. What it finds also goes into the folder `NOVA_PICTURES`.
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
    // `NOVA_PATHS`: others, with a blank between them.
    let paths = std::env::var("NOVA_PATHS").unwrap_or_else(|_| {
        ["", "&itself", "&older", "&sizeless", "&older&itself", "&older&itself&says=nothing"]
            .map(|it| format!("/chat?alone{it}"))
            .join(" ")
    });
    for path in paths.split(' ') {
        for (hand, by, every, many) in [("wheel", 100, 100, 50), ("two fingers", 12, 8, 500)] {
            for whose in ["bare", "held"] {
                let room = Room::new(&w, [0.0, 0.0, 1000.0, 800.0]);
                {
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
                }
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
                room.0.subviews().iter().for_each(|view| view.removeFromSuperview());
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
/// What a program has in memory, as the Activity Monitor counts it. None: it is gone.
pub fn weighs(id: i32) -> Option<u64> {
    // SAFETY: plain numbers, which live until the call returns.
    unsafe {
        let mut takes: libc::rusage_info_v2 = std::mem::zeroed();
        let told = libc::proc_pid_rusage(id, libc::RUSAGE_INFO_V2, (&raw mut takes).cast()) == 0;
        told.then_some(takes.ri_phys_footprint >> 20)
    }
}
