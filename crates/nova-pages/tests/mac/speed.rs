//! How long an agent waits for each step of an errand in the shop of `pages/heavy.rs`. It measures and claims nothing:
//! `cargo nextest run -p nova-pages --test mac --run-ignored only --no-capture`, on Windows with `--test pages`

use std::time::{Duration, Instant};

use nova_pages::*;

use crate::world;
use crate::world::ACCOUNT;
#[cfg(target_os = "macos")]
use crate::world::Room;

#[cfg(target_os = "macos")]
pub const ALL: &[(&str, fn())] = &[
    ("an_errand_step_by_step", errand),
    ("an_errand_with_and_without_a_kept_sign_in", errand_signed_in),
    ("ten_tabs_and_back", ten_tabs_and_back),
<<<<<<< the-base
||||||| 847d916c49
    ("by_hand_beside_the_bare_engine", by_hand),
    ("ten_errands_hidden_and_seen", hidden_and_seen),
    ("what_three_hidden_pages_cost", three_hidden),
    ("thirty_pages_of_one_agent", thirty),
    ("pictures_of_a_small_page", pictures_of_a_small_page),
    ("how_long_a_site_may_say_nothing", how_long_a_site_may_say_nothing),
=======
    ("by_hand_beside_the_bare_engine", by_hand),
    ("ten_errands_hidden_and_seen", hidden_and_seen),
    ("what_three_hidden_pages_cost", three_hidden),
    ("thirty_pages_of_one_agent", thirty),
    ("ten_pages_of_ten_agents", ten_agents),
    ("the_first_picture_of_a_page", first_pictures),
    ("what_a_list_of_trackers_costs", trackers),
    ("how_large_a_store_gets", how_large_a_store_gets),
    ("pictures_of_a_small_page", pictures_of_a_small_page),
    ("how_long_a_site_may_say_nothing", how_long_a_site_may_say_nothing),
>>>>>>> as-it-was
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
/// What a program has in memory, as the Activity Monitor counts it. None: it is gone.
pub fn weighs(id: i32) -> Option<u64> {
    // SAFETY: plain numbers, which live until the call returns.
    unsafe {
        let mut takes: libc::rusage_info_v2 = std::mem::zeroed();
        let told = libc::proc_pid_rusage(id, libc::RUSAGE_INFO_V2, (&raw mut takes).cast()) == 0;
        told.then_some(takes.ri_phys_footprint >> 20)
    }
}
<<<<<<< the-base
||||||| 847d916c49

#[cfg(target_os = "macos")]
/// An agent reads thirty pages in one turn and then thinks for a while.
fn thirty() {
    let (_data, w) = world();
    // Else it depends on what else runs here.
    w.pages.has_room(if std::env::var_os("SURF_NO_ROOM").is_some() { || false } else { || true });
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
=======

#[cfg(target_os = "macos")]
/// Ten helpers have read a page each and think: how many of those are awake, and what they hold.
fn ten_agents() {
    let (_data, w) = world();
    w.pages.has_room(|| true);
    w.draws();
    let room = Room::new(&w, [0.0, 0.0, 700.0, 800.0]);
    let does = |page: PageId, n: usize| {
        let (came, by) = (std::rc::Rc::new(std::cell::Cell::new(false)), uuid::Uuid::from_u128(n as u128 + 1));
        let (says, began) = (came.clone(), Instant::now());
        let want = Want::Run { program: "return read('css=header')".into(), folder: None };
        w.pages.ask(page, Ask { by, want, limit: Duration::from_secs(20) }, move |_| says.set(true));
        w.until("its words", || came.get());
        began.elapsed().as_millis()
    };
    let mut pages = vec![];
    for n in 0..10 {
        let path = ["/heavy/start", "/heavy/results?q=a", "/heavy/order"][n % 3].replace("start", &format!("c{n}"));
        let page = w.pages.open(ACCOUNT, &w.site.at(&path));
        w.pages.place(page, room.place());
        w.until("the page in its room", || room.page().is_some());
        let view = room.page().expect("the page in its room");
        // SAFETY: the engine's own way to say which program draws it.
        let program: i32 = unsafe { objc2::msg_send![&*view, _webProcessIdentifier] };
        w.pages.place(page, None);
        does(page, n);
        pages.push((page, program));
    }
    let slept = |page| {
        let news = w.news.borrow();
        let last = news
            .iter()
            .rev()
            .find_map(|(id, n)| if let News::Asleep(on) = n { (*id == page).then_some(*on) } else { None });
        last == Some(true)
    };
    let began = Instant::now();
    for at in [0, 60, 150, 200] {
        w.wait(Duration::from_secs(at).saturating_sub(began.elapsed()));
        let here: Vec<_> = pages.iter().filter_map(|(page, id)| Some((*page, weighs(*id)?))).collect();
        let asleep = here.iter().filter(|it| slept(it.0)).count();
        let sum = here.iter().map(|it| it.1).sum::<u64>();
        println!("after {at} s: {} awake, {asleep} asleep, {} away, {sum} MB", here.len() - asleep, 10 - here.len());
    }
    let mut took: Vec<_> = pages.iter().enumerate().map(|(n, (page, _))| does(*page, n)).collect();
    took.sort();
    println!("ms until its agent has read it again: {took:?}");
}

#[cfg(target_os = "macos")]
/// From the word that opens a page until something of it can be seen, for a tab of the person, and until an agent has read
/// it. The first of each is the one that the engine has ready or not.
fn first_pictures() {
    let (_data, w) = world();
    w.pages.has_room(|| true);
    w.draws();
    for path in ["/me", "/heavy/results?q=a"] {
        for (whose, profile) in [("the person's", Profile::Mine), ("an agent's", ACCOUNT)] {
            let mut all = vec![];
            for _ in 0..12 {
                let room = Room::new(&w, [0.0, 0.0, 1000.0, 800.0]);
                let began = Instant::now();
                let page = w.pages.open(profile, &w.site.at(path));
                if profile == Profile::Mine {
                    w.pages.place(page, room.place());
                    while room.page().is_none() {
                        w.breathe();
                    }
                    while w.js(&room, "performance.getEntriesByType('paint').length > 0") != "true" {
                        assert!(began.elapsed() < Duration::from_secs(20), "nothing was drawn");
                    }
                } else {
                    w.does(page, "look()");
                }
                all.push(began.elapsed().as_millis());
                w.pages.close(page);
                room.0.removeFromSuperview();
                w.wait(Duration::from_millis(400));
            }
            let first = all.remove(0);
            all.sort();
            println!("{path}, {whose}: first {first} ms, then {} ms in the middle, {} to {}", all[5], all[0], all[10]);
        }
    }
}

#[cfg(target_os = "macos")]
/// A list as long as the public ones, of made-up names: how long the engine takes to make it its own, once and at every later
/// start, what it takes on the disk and in a page, and how much later a page comes. Nova has no such list.
fn trackers() {
    use objc2_foundation::{NSError, NSString, NSURL};
    use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore};
    type Came = std::rc::Rc<std::cell::RefCell<Option<objc2::rc::Retained<WKContentRuleList>>>>;
    let (data, w) = world();
    w.draws();
    let at = data.path().join("lists");
    std::fs::create_dir(&at).expect("a folder");
    let one = |n: usize| {
        let filter = format!("^[^:]+:(//)?([^/]+\\\\.)?tracker{n}x{}\\\\.example[/:]", n * 7919 % 9973);
        format!(r#"{{"trigger":{{"url-filter":"{filter}","load-type":["third-party"]}},"action":{{"type":"block"}}}}"#)
    };
    let list = format!("[{}]", (0..50_000).map(one).collect::<Vec<_>>().join(","));
    let url = NSURL::fileURLWithPath(&NSString::from_str(&at.to_string_lossy()));
    // SAFETY: on the main thread, where the answers come too.
    let store = unsafe { WKContentRuleListStore::storeWithURL(Some(&url), main_thread()) }.expect("a store");
    let came: Came = Came::default();
    let says = |to: &Came| {
        let to = to.clone();
        block2::RcBlock::new(move |list: *mut WKContentRuleList, why: *mut NSError| {
            // SAFETY: the engine hands over a live list, or why there is none.
            let (list, why) = unsafe { (objc2::rc::Retained::retain(list), why.as_ref()) };
            assert!(list.is_some(), "{why:?}");
            *to.borrow_mut() = list;
        })
    };
    let (name, began) = (NSString::from_str("trackers"), Instant::now());
    // SAFETY: as above.
    unsafe {
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(&name),
            Some(&NSString::from_str(&list)),
            Some(&says(&came)),
        );
    }
    while came.borrow().is_none() {
        w.breathe();
    }
    let size = std::fs::read_dir(&at).expect("a folder").flatten().map(|it| it.metadata().map_or(0, |it| it.len()));
    println!(
        "50,000 rules, {} MB of words: made once in {} ms, {} MB on the disk",
        list.len() >> 20,
        began.elapsed().as_millis(),
        size.sum::<u64>() >> 20
    );
    let (again, began) = (Came::default(), Instant::now());
    // SAFETY: as above.
    unsafe { store.lookUpContentRuleListForIdentifier_completionHandler(Some(&name), Some(&says(&again))) };
    while again.borrow().is_none() {
        w.breathe();
    }
    println!("at a later start: {} ms", began.elapsed().as_millis());
    for with in [false, true] {
        let (mut took, mut holds) = (vec![], vec![]);
        for _ in 0..8 {
            let room = Room::new(&w, [0.0, 0.0, 1000.0, 800.0]);
            let page = w.pages.open(Profile::Mine, &w.site.at("/me"));
            w.pages.place(page, room.place());
            w.until("the page in its room", || room.page().is_some());
            w.hears(page, &News::Loaded { ok: true });
            let view = room.page().expect("the page in its room");
            if let Some(list) = again.borrow().as_ref().filter(|_| with) {
                // SAFETY: a live view on its own thread.
                unsafe { view.configuration().userContentController().addContentRuleList(list) };
            }
            w.clear();
            let began = Instant::now();
            w.pages.go(page, &w.site.at("/heavy/results?q=a"));
            w.hears(page, &News::Loaded { ok: true });
            took.push(began.elapsed().as_millis());
            // SAFETY: the engine's own way to say which program draws it.
            let program: i32 = unsafe { objc2::msg_send![&*view, _webProcessIdentifier] };
            holds.extend(weighs(program));
            w.pages.close(page);
            room.0.removeFromSuperview();
        }
        took.sort();
        holds.sort();
        println!("list {with}: a page is there after {} ms ({took:?}), its program holds {} MB", took[4], holds[4]);
    }
}

/// Four hundred pages with 4 MB each that the site lets one keep for a month: what of that stays on the disk.
#[cfg_attr(windows, test, ignore = "it only measures")]
fn how_large_a_store_gets() {
    fn size(at: &std::path::Path) -> u64 {
        let all = std::fs::read_dir(at).into_iter().flatten().flatten();
        all.map(|it| match it.file_type() {
            Ok(kind) if kind.is_dir() => size(&it.path()),
            Ok(kind) if kind.is_file() => it.metadata().map_or(0, |it| it.len()),
            _ => 0,
        })
        .sum()
    }
    let data = world::Data::new();
    let w = world::World::new(data.path());
    w.pages.has_room(|| true);
    let store = || {
        #[cfg(target_os = "macos")]
        {
            // The system keeps it by the name of this program, which is a test, and by the name of the store.
            let program = std::env::current_exe().expect("a program");
            let program = program.file_name().expect("a name").to_string_lossy().into_owned();
            let library = std::path::PathBuf::from(std::env::var_os("HOME").expect("a home")).join("Library");
            size(&library.join("WebKit").join(&program)) + size(&library.join("Caches").join(&program))
        }
        #[cfg(windows)]
        size(data.path())
    };
    let began = Instant::now();
    for n in 1..=400 {
        let page = w.pages.open(ACCOUNT, &w.site.at(&format!("/keeps-much?{n}")));
        w.until("the page", || w.heard(page, |it| matches!(it, News::Loaded { .. })));
        w.pages.close(page);
        w.clear();
        if n == 1 || n % 50 == 0 {
            w.wait(Duration::from_secs(2));
            println!(
                "after {n} pages, {} MB: {} MB on the disk, {} s",
                n * 4,
                store() >> 20,
                began.elapsed().as_secs()
            );
        }
        // Another machine may be slower than the time that a test has.
        if began.elapsed() > Duration::from_secs(230) {
            break;
        }
    }
}

#[cfg(target_os = "macos")]
/// An agent reads thirty pages in one turn and then thinks for a while.
fn thirty() {
    let (_data, w) = world();
    // Else it depends on what else runs here.
    w.pages.has_room(if std::env::var_os("SURF_NO_ROOM").is_some() { || false } else { || true });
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
>>>>>>> as-it-was
