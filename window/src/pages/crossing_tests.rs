//! Saved passwords come from one computer of a person to another, as they see it at both: two windows, each with its own
//! engine. All sites and passwords are made up, and Windows Hello or Touch ID says what the test says.

use iroh::address_lookup::memory::MemoryLookup;
use nova_model::passwords::{AskPasswords, Gives, PasswordsAsk, Wish};
use nova_model::{Down, Get, Up};
use nova_pages::others::Login;
use nova_pages::{Asking, Hello, Secret};
use uuid::Uuid;

use super::look_tests::Film;
use super::{signed, web};
use crate::devices::tests::{joined, screen};
use crate::first::round_tests::{Is, Makers, two_with};
use crate::nova::HERE;
use crate::tests::Screen;

const ALL: [(&str, &str, &str); 4] = [
    ("https://bread.example", "ada", "made-up-1"),
    ("https://bread.example", "bob", "made-up-2"),
    ("https://bank.example", "ada", "made-up-3"),
    ("https://mail.example", "ada", "made-up-4"),
];
const LINE: &str = "#set-over-0";
const NOBODY: &str = "a computer that nobody paired";

/// They are saved at this computer, as if the person had kept each at its site.
fn saves(s: &mut Screen, all: &[(&str, &str, &str)]) {
    let new = |(origin, name, words): &(&str, &str, &str)| Login {
        origin: (*origin).into(),
        name: (*name).into(),
        secret: Secret::new((*words).into()),
    };
    let n = &mut s.window.nova;
    let (doors, _) = signed::logins(n).keep_all(all.iter().map(new).collect()).unwrap();
    signed::doors(n, doors);
}

/// The password that is saved there, if one is. Only sealed does one come out.
fn has(s: &mut Screen, origin: &str, name: &str) -> Option<String> {
    let (asks, all) = (Asking::new().unwrap(), signed::logins(&mut s.window.nova));
    let (sealed, _) = all.gives(asks.wish(), &[(origin.into(), name.into())]).ok()?;
    asks.opens(&sealed).unwrap().pop().map(|it| it.secret.into_words().to_string())
}

fn nothing(s: &mut Screen) -> bool {
    ALL.iter().all(|it| has(s, it.0, it.1).is_none())
}

/// Until that is so, and both computers go on meanwhile.
fn both(a: &mut Screen, b: &mut Screen, what: &str, so: impl Fn(&Screen, &Screen) -> bool) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !so(a, b) {
        assert!(std::time::Instant::now() < end, "never: {what}\nthere: {}\nhere: {}", a.text(), b.text());
        a.run(16.0);
        b.run(16.0);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The Desk, where all are saved, and the Laptop that was paired with it just now, with its sheet open.
fn two() -> (Screen, Screen) {
    let book = MemoryLookup::new();
    let mut a = screen("Desk", &book);
    saves(&mut a, &ALL);
    let (mut b, _) = joined(&mut a, &book);
    b.until("whether the Desk may, too", |s| !s.all("#yes-no").is_empty());
    b.press("#yes-no");
    b.run(500.0);
    b.press("#setup-here");
    both(&mut a, &mut b, "how many there are", |_, b| b.says(LINE).contains("4 passwords"));
    b.run(300.0);
    (a, b)
}

/// The press at the Laptop, and the question at the Desk.
fn asks(a: &mut Screen, b: &mut Screen) {
    b.press(LINE);
    both(a, b, "the question", |a, _| !a.all("#yes-picks").is_empty());
    a.run(400.0);
}

fn hello(s: &mut Screen, says: impl IntoIterator<Item = Hello>) {
    web(&mut s.window.nova).signed.hello.0.extend(says);
}

fn opens() -> Hello {
    Hello::Signed(zeroize::Zeroizing::new(b"what Hello signs for me".to_vec()))
}

/// Who gives sees who asks and how many go, banks and mail first, and only what still has its tick goes.
#[test]
fn only_what_has_its_tick_comes_over_and_one_yes_at_the_other_computer_gives_it() {
    let (mut a, mut b) = two();
    assert!(b.says(LINE).contains("From Desk") && b.says(LINE).contains("Bring over"), "{}", b.says(LINE));
    asks(&mut a, &mut b);
    assert_eq!(a.says(".yes-title"), "Give your passwords to Laptop?");
    assert!(a.says(".yes-line").contains("also after you remove that computer"), "{}", a.says(".yes-line"));
    assert_eq!(a.says("#yes"), "Give 4");
    assert_eq!(a.window.ui.focused(), Some(a.one("#yes-no")), "an Enter that was meant for something else is no yes");
    assert!(a.says("#yes-group-0").contains("Banks and mail"), "{}", a.says("#yes-picks"));
    assert_eq!(a.each("[id^=\"yes-pick-0-\"] .yes-pick-name"), ["bank.example", "mail.example"]);
    assert!(b.says(LINE).contains("Say yes on Desk") && nothing(&mut b), "{}", b.says(LINE));

    hello(&mut a, [opens()]);
    a.press("#yes-pick-0-0");
    a.run(32.0);
    assert_eq!(a.says("#yes"), "Give 3");
    assert_eq!(web(&mut a.window.nova).signed.hello.1, 0, "nobody is asked before the yes");
    a.press("#yes");
    both(&mut a, &mut b, "they came", |_, b| !b.all("#set-over-0 .set-tick").is_empty());
    assert_eq!(web(&mut a.window.nova).signed.hello.1, 1, "whoever sits at the Desk shows that it is them");
    assert!(b.says(LINE).contains("3 passwords"), "{}", b.says(LINE));
    assert_eq!(has(&mut b, "https://bank.example", "ada"), None, "it had no tick");
    for it in ALL.iter().filter(|it| it.0 != "https://bank.example") {
        assert_eq!(has(&mut b, it.0, it.1).as_deref(), Some(it.2));
        assert_eq!(has(&mut a, it.0, it.1).as_deref(), Some(it.2), "and the Desk still has it");
    }
    both(&mut a, &mut b, "the question goes by itself", |a, _| a.all("#yes-picks").is_empty());
}

/// With no tick at all there is no yes, and a group gives and takes all of its ticks.
#[test]
fn a_group_takes_its_ticks_away_at_once_and_none_at_all_is_no_yes() {
    let (mut a, mut b) = two();
    asks(&mut a, &mut b);
    a.press("#yes-group-0");
    a.run(32.0);
    assert_eq!(a.says("#yes"), "Give 2");
    a.press("#yes-group-1");
    a.run(32.0);
    assert!(a.window.ui.attr(a.one("#yes"), "disabled").is_some(), "{}", a.says("#yes"));
    a.press("#yes-group-0");
    a.run(32.0);
    assert_eq!(a.says("#yes"), "Give 2");
}

/// Closed is no. The question stays with the reason, and what had no tick still has none.
#[test]
fn nothing_goes_while_hello_does_not_open_and_the_question_stays() {
    let (mut a, mut b) = two();
    asks(&mut a, &mut b);
    a.press("#yes-pick-0-1");
    hello(&mut a, [Hello::Closed, opens()]);
    a.press("#yes");
    a.run(300.0);
    assert!(a.says(".yes-line.wrong").contains("did not open, so nothing went"), "{}", a.text());
    both(&mut a, &mut b, "it still waits", |_, b| b.says(LINE).contains("Say yes on Desk"));
    assert!(nothing(&mut b));
    assert_eq!(a.says("#yes"), "Give 3", "the tick is still away");
    a.press("#yes");
    both(&mut a, &mut b, "they came", |_, b| !b.all("#set-over-0 .set-tick").is_empty());
    assert_eq!(has(&mut b, "https://mail.example", "ada"), None);
    assert_eq!(web(&mut a.window.nova).signed.hello.1, 2);
}

#[test]
fn a_no_at_the_other_computer_brings_nothing_and_says_so() {
    let (mut a, mut b) = two();
    asks(&mut a, &mut b);
    a.press("#yes-no");
    both(&mut a, &mut b, "the no", |_, b| b.says(LINE).contains("Desk gave none"));
    assert!(b.says(LINE).contains("Try again") && nothing(&mut b), "{}", b.says(LINE));
    assert_eq!(web(&mut a.window.nova).signed.hello.1, 0);
}

/// Taken back, the question goes there. A new one has a key of its own.
#[test]
fn whoever_takes_it_back_gets_nothing_and_the_question_goes_there() {
    let (mut a, mut b) = two();
    asks(&mut a, &mut b);
    b.press(LINE);
    both(&mut a, &mut b, "the question goes", |a, _| a.all("#yes-picks").is_empty());
    both(&mut a, &mut b, "it can be begun anew", |_, b| b.says(LINE).contains("Bring over"));
    assert!(nothing(&mut b));
    a.run(500.0);
    asks(&mut a, &mut b);
    a.press("#yes");
    both(&mut a, &mut b, "they came", |_, b| !b.all("#set-over-0 .set-tick").is_empty());
    assert_eq!(has(&mut b, ALL[0].0, ALL[0].1).as_deref(), Some(ALL[0].2));
}

/// The window that asked closes in the middle, and its key is gone with it.
#[test]
fn the_question_goes_with_the_window_that_asked_and_nothing_is_given() {
    let (mut a, mut b) = two();
    asks(&mut a, &mut b);
    drop(b);
    a.until("the question goes", |a| a.all("#yes-picks").is_empty());
    a.run(500.0);
    let gives = |it: &Up| {
        let Up::Get { get: Get::Passwords(AskPasswords::Says { gives, .. }), .. } = it else { return false };
        matches!(gives, Some(Gives::Sealed(_)))
    };
    assert!(!a.window.nova.asked.iter().any(gives));
}

/// What a person has at this computer already is theirs, also when the other one has something else for the same place.
#[test]
fn what_is_saved_here_already_stays_as_it_is() {
    let (mut a, mut b) = two();
    saves(&mut b, &[("https://bread.example", "ada", "my-own")]);
    asks(&mut a, &mut b);
    a.press("#yes");
    both(&mut a, &mut b, "they came", |_, b| !b.all("#set-over-0 .set-tick").is_empty());
    assert!(b.says(LINE).contains("3 passwords"), "only the new ones count: {}", b.says(LINE));
    assert_eq!(has(&mut b, "https://bread.example", "ada").as_deref(), Some("my-own"));
}

/// Neither computer writes a password into a file, and what the window says to its engine names no site.
#[test]
fn no_password_lies_in_a_file_and_the_engine_hears_no_site() {
    let (mut a, mut b) = two();
    asks(&mut a, &mut b);
    a.press("#yes");
    both(&mut a, &mut b, "they came", |_, b| !b.all("#set-over-0 .set-tick").is_empty());
    a.run(1500.0);
    b.run(1500.0);
    let mut folders = vec![a.window.nova.data.clone(), b.window.nova.data.clone()];
    let mut read = 0;
    while let Some(folder) = folders.pop() {
        for it in std::fs::read_dir(folder).unwrap().flatten() {
            let path = it.path();
            if path.is_dir() {
                folders.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                read += 1;
                assert!(!bytes.windows(8).any(|it| it == b"made-up-"), "{}", path.display());
            }
        }
    }
    assert!(read > 5, "it looked into {read} files");
    for s in [&a, &b] {
        let ours = |it: &&Up| matches!(it, Up::Get { get: Get::Passwords(_), .. });
        let said: Vec<_> = s.window.nova.asked.iter().filter(ours).collect();
        assert!(!said.is_empty());
        let said = serde_json::to_string(&said).unwrap();
        assert!(!said.contains(".example") && !said.contains("made-up") && !said.contains("bob"), "{said}");
    }
}

/// Removing a computer takes no password back, and that is said where one removes it.
#[test]
fn a_computer_that_got_some_keeps_them_and_that_stands_beside_remove() {
    let (mut a, mut b) = two();
    a.until("the Laptop", |s| !s.all("[id^=\"phone-\"] .entry").is_empty());
    a.press("[id^=\"phone-\"] .entry");
    a.run(300.0);
    assert!(a.all(".device-keeps").is_empty(), "it got nothing so far");
    asks(&mut a, &mut b);
    a.press("#yes");
    both(&mut a, &mut b, "they came", |a, b| {
        !b.all("#set-over-0 .set-tick").is_empty() && a.all("#yes-picks").is_empty()
    });
    a.run(300.0);
    if a.all(".device-keeps").is_empty() {
        a.press("[id^=\"phone-\"] .entry");
        a.run(300.0);
    }
    assert_eq!(a.says(".device-keeps"), "It has 4 passwords from here and keeps them");
}

/// Only the engine of this very computer can ask, and take a question back. A window here is linked with other engines too.
#[test]
fn a_question_that_comes_from_another_computer_by_itself_is_none() {
    let mut s = Screen::new();
    saves(&mut s, &ALL);
    let wish = Some(Wish { id: Uuid::new_v4(), lock: "AAAA".into() });
    let ask = PasswordsAsk { id: Uuid::new_v4(), device: "one".into(), name: "Office PC".into(), wish };
    s.window.nova.hear(NOBODY, vec![Down::Passwords(ask.clone())]);
    s.run(300.0);
    assert!(s.all("#yes-picks").is_empty(), "{}", s.text());
    s.window.nova.hear(HERE, vec![Down::Passwords(ask.clone())]);
    s.run(300.0);
    assert_eq!(s.says(".yes-title"), "Give your passwords to Office PC?");
    s.window.nova.hear(NOBODY, vec![Down::PageCut { id: ask.id }]);
    s.run(300.0);
    assert_eq!(s.all("#yes-picks").len(), 1);
    s.window.nova.hear(HERE, vec![Down::PageCut { id: ask.id }]);
    s.run(600.0);
    assert!(s.all("#yes-picks").is_empty(), "nobody waits any more");
}

/// What hurts most when it is lost is seen first, whatever its address looks like. The rest is one line.
#[test]
fn banks_and_mail_are_seen_first_and_hundreds_of_others_are_one_line() {
    let mut s = Screen::new();
    let many: Vec<_> = (0..180).map(|n| format!("https://shop-{n}.example")).collect();
    let all: Vec<_> = many.iter().map(|it| (&**it, "ada", "made-up")).collect();
    saves(&mut s, &all);
    let first = ["https://mail.proton.me", "https://www.paypal.com", "https://web.de", "https://my-bank.example"];
    saves(&mut s, &first.map(|it| (it, "ada", "made-up")));
    // Any page can begin with that word.
    saves(&mut s, &[("https://web.bread.example", "ada", "made-up")]);
    let wish = Some(Wish { id: Uuid::new_v4(), lock: "AAAA".into() });
    let ask = PasswordsAsk { id: Uuid::new_v4(), device: "one".into(), name: "Office PC".into(), wish };
    s.window.nova.hear(HERE, vec![Down::Passwords(ask)]);
    s.run(300.0);
    assert_eq!(s.says("#yes"), "Give 185");
    let mut seen = s.each("[id^=\"yes-pick-\"] .yes-pick-name");
    seen.sort();
    assert_eq!(seen, ["mail.proton.me", "my-bank.example", "web.de", "www.paypal.com"]);
    assert!(s.says("#yes-group-1").contains("181"), "{}", s.says("#yes-picks"));
    let ends: Vec<_> = s.all(".yes-many").into_iter().map(|it| s.rect(it)).map(|it| it[0] + it[2]).collect();
    assert!(ends.len() == 2 && (ends[0] - ends[1]).abs() < 0.5, "the numbers stand under each other: {ends:?}");
    // A key that nobody can seal for gets nothing, and the reason stands there.
    s.press("#yes");
    s.run(300.0);
    assert!(s.says(".yes-line.wrong").contains("did not ask in a way that Nova knows"), "{}", s.text());
}

/// A new computer beside the old one, from its first page: one press here, one there, one here.
fn new_computer() -> (Screen, Screen, Makers) {
    let here = [("codex", "Codex", Is::Out), ("grok", "Grok Build", Is::Out)];
    let (mut a, mut b, makers) = two_with(&[("codex", "Codex")], &here, None, |a| {
        let many: Vec<_> = (0..180).map(|n| format!("https://shop-{n}.example")).collect();
        let all: Vec<_> = many.iter().map(|it| (&**it, "ada", "made-up-0")).collect();
        saves(a, &all);
        saves(a, &ALL);
    });
    for s in [&mut a, &mut b] {
        s.press("#settings-close");
        s.run(400.0);
    }
    both(&mut a, &mut b, "how many there are", |_, b| b.says("#whole-card").contains("184 passwords"));
    (a, b, makers)
}

#[test]
fn three_presses_bring_the_passwords_and_sign_in_to_all() {
    let (mut a, mut b, makers) = new_computer();
    assert_eq!(b.says("#over-0"), "Bring over");
    b.press("#over-0");
    both(&mut a, &mut b, "the question", |a, _| !a.all("#yes-picks").is_empty());
    a.run(400.0);
    a.press("#yes");
    both(&mut a, &mut b, "they came", |_, b| b.all("#over-0").is_empty());
    assert!(b.says("#whole-card").contains("From Desk: 184 passwords"), "{}", b.says("#whole-card"));
    b.press("#sign-in-all");
    for agent in ["codex", "grok"] {
        makers.yes(agent);
    }
    crate::first::round_tests::waits(&mut b, "the end", |s| s.says("#whole-card").contains("3 work here"));
    assert_eq!(has(&mut b, ALL[2].0, ALL[2].1).as_deref(), Some(ALL[2].2));
    a.run(16.0);
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "takes pictures"]
fn pictures_of_passwords_from_another_computer() {
    const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (480.0, 800.0)];
    let (mut a, mut b, _makers) = new_computer();
    for s in [&mut a, &mut b] {
        s.window.nova.act(|d| _ = d.set("frame", "night"));
        s.run(600.0);
    }
    b.shots("bring-1-card", &SIZES, 400.0);
    b.window.ui.set_viewport(1440.0, 900.0, 2.0);
    b.run(300.0);
    b.press("#connections");
    b.run(400.0);
    b.press("#setup-here");
    both(&mut a, &mut b, "how many there are", |_, b| b.says(LINE).contains("184 passwords"));
    b.shots("bring-2-sheet", &SIZES, 400.0);
    b.press(LINE);
    both(&mut a, &mut b, "the question", |a, _| !a.all("#yes-picks").is_empty());
    b.shots("bring-3-waits", &SIZES, 400.0);
    a.shots("bring-4-question", &SIZES, 600.0);
    hello(&mut a, [Hello::Closed, opens()]);
    a.press("#yes");
    a.shots("bring-5-closed", &SIZES, 400.0);
    a.press("#yes");
    both(&mut a, &mut b, "they came", |_, b| !b.all("#set-over-0 .set-tick").is_empty());
    b.shots("bring-6-came", &SIZES, 400.0);
}

/// The three presses, each window in a film of its own with the same clock, to be laid side by side.
#[test]
#[ignore = "a film"]
fn film_of_the_three_presses() {
    let (a, b, makers) = new_computer();
    let mut a = Film::of("three-presses-there", a, "night", (720, 800));
    let mut b = Film::of("three-presses-here", b, "night", (720, 800));
    fn rolls(a: &mut Film, b: &mut Film, ms: f64) {
        a.rolls(ms);
        b.rolls(ms);
    }
    fn waits(a: &mut Film, b: &mut Film, what: &str, so: impl Fn(&Screen, &Screen) -> bool) {
        for _ in 0..400 {
            if so(&a.s, &b.s) {
                return;
            }
            rolls(a, b, 50.0);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("never: {what}\n{}\n{}", a.s.text(), b.s.text());
    }
    // A press takes the time of its own film, and the other one goes on meanwhile.
    fn taps(it: &mut Film, other: &mut Film, what: &str) {
        let node = it.s.one(what);
        it.taps(node);
        other.rolls(150.0);
    }
    rolls(&mut a, &mut b, 1200.0);
    taps(&mut b, &mut a, "#over-0");
    waits(&mut a, &mut b, "the question", |a, _| !a.all("#yes-picks").is_empty());
    rolls(&mut a, &mut b, 2200.0);
    taps(&mut a, &mut b, "#yes");
    waits(&mut a, &mut b, "they came", |_, b| b.all("#over-0").is_empty());
    rolls(&mut a, &mut b, 1500.0);
    taps(&mut b, &mut a, "#sign-in-all");
    for agent in ["codex", "grok"] {
        rolls(&mut a, &mut b, 900.0);
        makers.yes(agent);
    }
    waits(&mut a, &mut b, "the end", |_, b| b.says("#whole-card").contains("3 work here"));
    rolls(&mut a, &mut b, 1500.0);
    a.is_whole();
    b.is_whole();
}
