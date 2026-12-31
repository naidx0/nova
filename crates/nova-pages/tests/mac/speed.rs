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
