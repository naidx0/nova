//! Saved passwords come from one computer of a person to another, as they see it at both: two windows, each with its own
//! engine. All sites and passwords are made up, and Windows Hello or Touch ID says what the test says.

use std::rc::Rc;
use std::sync::{Arc, Mutex};

use iroh::address_lookup::memory::MemoryLookup;
use nova_model::passwords::{AskPasswords, Gives, GotPasswords, PasswordsAsk, Sealed, Wish};
use nova_model::{Down, Get, Got, Up};
use nova_pages::others::Login;
use nova_pages::{Asking, Hello, Keys, Logins, Secret};
use uuid::Uuid;

use super::look_tests::Film;
use super::{crossing, signed, web};
use crate::control::cookbook;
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
/// The same while something is new of which one can choose. Two presses stand in it then, and `LINE` is the one that brings all.
const OFFERS: &str = ".set-two";
/// The sites in the question, without the names of their groups.
const PICKS: &str = "[id^=\"yes-pick-\"] .yes-pick-name";
const NOBODY: &str = "a computer that nobody paired";

/// They are saved at this computer, as if the person had kept each at its site.
fn saves(s: &mut Screen, all: &[(&str, &str, &str)]) {
    let new = |(origin, name, words): &(&str, &str, &str)| Login {
        origin: (*origin).into(),
        name: (*name).into(),
        secret: Secret::new((*words).into()),
    };
    let n = &mut s.window.nova;
    let new = signed::logins(n).keep_all(all.iter().map(new).collect(), false).unwrap().new;
    signed::doors(n, &new);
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
    let (mut a, mut b) = two_of(|a| saves(a, &ALL));
    both(&mut a, &mut b, "how many there are", |_, b| b.says(LINE).contains("4 passwords"));
    b.run(300.0);
    (a, b)
}

/// The same, with what this puts into the Desk.
fn two_of(has: impl FnOnce(&mut Screen)) -> (Screen, Screen) {
    let book = MemoryLookup::new();
    let mut a = screen("Desk", &book);
    has(&mut a);
    let (mut b, _) = joined(&mut a, &book);
    b.until("whether the Desk may, too", |s| !s.all("#yes-no").is_empty());
    b.press("#yes-no");
    b.run(500.0);
    b.adds("#setup-here");
    b.run(300.0);
    (a, b)
}

/// The press at the Laptop, and the question at the Desk.
fn asks(a: &mut Screen, b: &mut Screen) {
    can_lock(b);
    b.press(LINE);
    both(a, b, "the question", |a, _| !a.all("#yes-picks").is_empty());
    a.run(400.0);
}

/// Nothing comes to a computer that cannot lock it, so the Laptop has a Hello, where a test says nothing else of it.
fn can_lock(s: &mut Screen) {
    if !signed::logins(&mut s.window.nova).can_seal() && web(&mut s.window.nova).signed.hello.0.is_empty() {
        hello(s, [opens()]);
    }
}

fn hello(s: &mut Screen, says: impl IntoIterator<Item = Hello>) {
    web(&mut s.window.nova).signed.hello.0.extend(says);
}

fn opens() -> Hello {
    Hello::Signed(zeroize::Zeroizing::new(b"what Hello signs for me".to_vec()))
}

/// Another computer that asks here, and the key that it keeps.
fn wants(name: &str) -> (Asking, PasswordsAsk) {
    let key = Asking::new().unwrap();
    let wish = Some(key.wish().clone());
    (key, PasswordsAsk { id: Uuid::new_v4(), device: name.into(), name: name.into(), wish, which: false })
}

fn bye(s: &mut Screen, road: &str) {
    s.window.nova.hear(road, vec![Down::Bye { words: nova_model::AWAY.into() }]);
    s.run(600.0);
}

/// Its engine is heard no more: it knows nothing of a question that a test makes up, and it would say at once that nobody
/// waits for the answer.
fn alone(mut s: Screen) -> Screen {
    s.window.nova.by_itself();
    s
}

fn asked(s: &mut Screen, ask: &PasswordsAsk) {
    s.window.nova.hear(HERE, vec![Down::Passwords(ask.clone())]);
    s.run(600.0);
}

/// What this window told its engine of the passwords, the oldest first.
fn said(s: &Screen) -> Vec<(u64, AskPasswords)> {
    let one = |it: &Up| if let Up::Get { id, get: Get::Passwords(ask) } = it { Some((*id, ask.clone())) } else { None };
    s.window.nova.asked.iter().filter_map(one).collect()
}

/// What went from here: under which number, to which question, and the piece.
fn went(s: &Screen) -> Vec<(u64, Uuid, Sealed)> {
    let one = |(no, ask)| match ask {
        AskPasswords::Says { id, gives: Some(Gives::Sealed(it)) } => Some((no, id, it)),
        _ => None,
    };
    said(s).into_iter().filter_map(one).collect()
}

fn brings(s: &Screen) -> usize {
    said(s).iter().filter(|it| matches!(it.1, AskPasswords::Bring { .. })).count()
}

/// The engine says that it took what went.
fn took(s: &mut Screen, no: u64) {
    s.window.nova.hear(HERE, vec![Down::Got { id: no, got: Ok(Got::Passwords(GotPasswords::Heard)) }]);
    s.run(1500.0);
}

/// Who gives sees who asks and how many go, banks and mail first, and only what still has its tick goes.
#[test]
fn only_what_has_its_tick_comes_over_and_one_yes_at_the_other_computer_gives_it() {
    let (mut a, mut b) = two();
    assert!(b.says(LINE).contains("From Desk") && b.says(LINE).contains("Import"), "{}", b.says(LINE));
    asks(&mut a, &mut b);
    assert_eq!(a.says(".yes-title"), "Send your passwords to Laptop?");
    assert!(
        a.says(".yes-line").contains("They stay on that computer even if you remove it from Nova"),
        "{}",
        a.says(".yes-line")
    );
    assert_eq!(a.says("#yes"), "Send 4");
    // An Enter that was meant for something else is no yes and no no.
    a.key(stencil_ui::Key::Enter, Default::default());
    a.run(300.0);
    assert_eq!(a.says("#yes"), "Send 4");
    assert_eq!(web(&mut a.window.nova).signed.hello.1, 0);
    assert!(a.says("#yes-group-0").contains("Banking and email"), "{}", a.says("#yes-picks"));
    assert_eq!(a.each("[id^=\"yes-pick-0-\"] .yes-pick-name"), ["bank.example", "mail.example"]);
    assert!(b.says(LINE).contains("Approve on Desk") && nothing(&mut b), "{}", b.says(LINE));

    hello(&mut a, [opens()]);
    a.press("#yes-pick-0-0");
    a.run(32.0);
    assert_eq!(a.says("#yes"), "Send 3");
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
    assert_eq!(a.says("#yes"), "Send 2");
    a.press("#yes-group-1");
    a.run(32.0);
    assert!(a.window.ui.attr(a.one("#yes"), "disabled").is_some(), "{}", a.says("#yes"));
    a.press("#yes-group-0");
    a.run(32.0);
    assert_eq!(a.says("#yes"), "Send 2");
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
    assert!(a.says(".yes-line.wrong").contains("didn't confirm, so nothing was sent"), "{}", a.text());
    both(&mut a, &mut b, "it still waits", |_, b| b.says(LINE).contains("Approve on Desk"));
    assert!(nothing(&mut b));
    assert_eq!(a.says("#yes"), "Send 3", "the tick is still away");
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
    both(&mut a, &mut b, "it can be begun anew", |_, b| b.says(LINE).contains("Import"));
    assert!(nothing(&mut b));
    a.run(500.0);
    asks(&mut a, &mut b);
    a.press("#yes");
    both(&mut a, &mut b, "they came", |_, b| !b.all("#set-over-0 .set-tick").is_empty());
    assert_eq!(has(&mut b, ALL[0].0, ALL[0].1).as_deref(), Some(ALL[0].2));
}

type Came = Rc<std::cell::RefCell<Option<Result<Vec<String>, String>>>>;

/// The press "Ask Desk for it" on a page at the Laptop.
fn wants_one(b: &mut Screen, origin: &str, name: Option<&str>) -> Came {
    can_lock(b);
    let road = b.window.nova.desk.own_computers().into_iter().find_map(|(_, it)| it.road.filter(|it| *it != HERE));
    let (road, came) = (road.expect("the Desk").to_owned(), Came::default());
    let into = came.clone();
    crossing::ask_for_one(&mut b.window.nova, &road, origin, name, move |_, it| *into.borrow_mut() = Some(it));
    came
}

fn came(a: &mut Screen, b: &mut Screen, it: &Came) -> Result<Vec<String>, String> {
    both(a, b, "what came of it", |_, _| it.borrow().is_some());
    it.take().unwrap()
}

/// Who gives it reads for which computer, for which site and as whom. All else stays there, and stays on offer.
#[test]
fn one_password_comes_after_one_yes_and_no_other_goes_with_it() {
    let (mut a, mut b) = two();
    let it = wants_one(&mut b, ALL[0].0, Some(ALL[0].1));
    both(&mut a, &mut b, "the question", |a, _| !a.all("#yes").is_empty());
    a.run(400.0);
    let says = a.text();
    assert!(says.contains("Send your password for bread.example to Laptop?") && says.contains("As ada."), "{says}");
    assert!(a.all("#yes-picks").is_empty() && !says.contains("bob") && !says.contains("bank"), "{says}");
    assert_eq!(a.says("#yes"), "Send");
    a.press("#yes");
    assert_eq!(came(&mut a, &mut b, &it), Ok(vec!["ada".to_owned()]));
    assert_eq!(has(&mut b, ALL[0].0, ALL[0].1).as_deref(), Some(ALL[0].2));
    assert!(ALL[1..].iter().all(|it| has(&mut b, it.0, it.1).is_none()), "nothing else came");
    let line = b.says(LINE);
    assert!(line.contains("Import"), "the others are still to come: {line}");
    // Another password there is a newer one: whoever asks for this very one gets it.
    let new = Secret::new("made-up-new".into());
    signed::logins(&mut a.window.nova).keep(ALL[0].0, ALL[0].1, new).unwrap();
    a.run(1500.0);
    let it = wants_one(&mut b, ALL[0].0, Some(ALL[0].1));
    both(&mut a, &mut b, "the question", |a, _| !a.all("#yes").is_empty());
    a.press("#yes");
    assert!(came(&mut a, &mut b, &it).is_ok());
    assert_eq!(has(&mut b, ALL[0].0, ALL[0].1).as_deref(), Some("made-up-new"));
}

/// Nobody here knows who signs in there. Over there the person picks.
#[test]
fn of_several_at_one_site_the_person_over_there_picks() {
    let (mut a, mut b) = two();
    let it = wants_one(&mut b, ALL[0].0, None);
    both(&mut a, &mut b, "the question", |a, _| !a.all("#yes-picks").is_empty());
    a.run(400.0);
    assert_eq!(a.each(PICKS), ["ada", "bob"]);
    a.press("#yes");
    a.run(300.0);
    assert!(it.borrow().is_none() && went(&a).is_empty(), "none of them has a tick so far");
    a.press("#yes-pick-0-1");
    a.press("#yes");
    assert_eq!(came(&mut a, &mut b, &it), Ok(vec!["bob".to_owned()]));
    assert!(has(&mut b, ALL[1].0, ALL[1].1).is_some() && has(&mut b, ALL[0].0, ALL[0].1).is_none());
}

/// Only the very address counts, and whoever has none is not asked.
#[test]
fn for_a_password_that_is_not_there_nobody_is_asked() {
    let (mut a, mut b) = two();
    let asked = |a: &Screen| {
        said(a).iter().any(|it| matches!(it.1, AskPasswords::Says { gives: None | Some(Gives::Sealed(_)), .. }))
    };
    for (origin, name) in [
        ("https://cake.example", None),
        ("https://www.bread.example", Some("ada")),
        ("http://bread.example", Some("ada")),
        ("https://bread.example", Some("eve")),
    ] {
        let it = wants_one(&mut b, origin, name);
        let why = came(&mut a, &mut b, &it).unwrap_err();
        assert!(why.starts_with("Desk has no password for "), "{origin}: {why}");
        assert!(a.all("#yes").is_empty() && !asked(&a), "{origin}");
    }
}

#[test]
fn a_no_and_one_that_is_taken_back_bring_nothing() {
    let (mut a, mut b) = two();
    let it = wants_one(&mut b, ALL[0].0, Some(ALL[0].1));
    both(&mut a, &mut b, "the question", |a, _| !a.all("#yes-no").is_empty());
    a.run(400.0);
    a.press("#yes-no");
    assert!(came(&mut a, &mut b, &it).unwrap_err().contains("Desk gave none"));
    a.run(1000.0);
    let it = wants_one(&mut b, ALL[0].0, Some(ALL[0].1));
    both(&mut a, &mut b, "the question", |a, _| !a.all("#yes").is_empty());
    crossing::no_more_of_one(&mut b.window.nova);
    assert!(it.take().unwrap().is_err());
    both(&mut a, &mut b, "the question goes", |a, _| a.all("#yes").is_empty());
    assert!(nothing(&mut b));
    // Hello is closed at a computer that never locked anything: nobody goes to the other one for nothing.
    drop((a, b));
    nova_pages::closes();
    let (mut a, mut b) = two();
    hello(&mut b, [Hello::Closed]);
    let it = wants_one(&mut b, ALL[0].0, Some(ALL[0].1));
    assert!(came(&mut a, &mut b, &it).is_err());
    assert!(a.all("#yes").is_empty() && nothing(&mut b));
}

/// The same holds for one as for all of them: nothing comes to a computer that cannot lock it, and nobody is asked there.
#[test]
fn one_password_does_not_come_to_a_computer_that_cannot_lock_it() {
    for says in [Hello::Unfit, Hello::NotThere] {
        let (mut a, mut b) = two();
        nova_pages::closes();
        web(&mut b.window.nova).signed.hello.0.clear();
        hello(&mut b, [says]);
        let it = wants_one(&mut b, ALL[0].0, Some(ALL[0].1));
        let came = came(&mut a, &mut b, &it);
        assert!(came.as_ref().is_err_and(|why| why.contains("can't lock passwords")), "{came:?}");
        assert!(a.all("#yes").is_empty() && nothing(&mut b));
    }
}

/// A computer that sends another password than the one that was asked for is not believed.
#[test]
fn another_password_than_the_one_asked_for_is_not_kept() {
    let (a, b) = two();
    drop(a);
    let mut b = alone(b);
    let answers = |b: &mut Screen, id, got| {
        b.window.nova.hear(HERE, vec![Down::Got { id, got: Ok(Got::Passwords(got)) }]);
        b.run(100.0);
    };
    // Nobody has to ask the system first: that answers from a thread, and nobody hears those now.
    signed::logins(&mut b.window.nova).opens(b"what Hello signs for me", &[]).unwrap();
    let other = Logins::new(Arc::new(signed::Memory::default()));
    for (origin, name) in [(ALL[2].0, "ada"), (ALL[0].0, "bob")] {
        other.keep(origin, name, Secret::new("made-up-9".into())).unwrap();
        let before = said(&b).len();
        let it = wants_one(&mut b, ALL[0].0, Some("ada"));
        b.run(50.0);
        let all = vec![nova_pages::mark("me", ALL[0].0, "ada")];
        let id = said(&b).pop().unwrap().0;
        answers(&mut b, id, GotPasswords::Which(nova_model::passwords::Marks { of: "me".into(), all, left: vec![] }));
        let wish = |b: &Screen| {
            said(b).into_iter().skip(before).find_map(|(id, it)| match it {
                AskPasswords::Bring { wish, .. } => Some((id, wish)),
                _ => None,
            })
        };
        let (id, wish) = wish(&b).expect("the person there is asked");
        let (sealed, _) = other.gives(&wish, &[(origin.into(), name.into())]).unwrap();
        answers(&mut b, id, GotPasswords::Sealed(sealed));
        assert!(it.take().unwrap().unwrap_err().contains("Nothing was saved"), "{origin}");
        assert!(has(&mut b, origin, name).is_none());
    }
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
    a.press("#connections");
    a.home();
    a.until("the Laptop", |s| !s.all("[id^=\"phone-\"]").is_empty());
    a.press("[id^=\"phone-\"]");
    a.run(300.0);
    assert!(a.all(".device-keeps").is_empty(), "it got nothing so far");
    asks(&mut a, &mut b);
    a.press("#yes");
    both(&mut a, &mut b, "they came", |a, b| {
        !b.all("#set-over-0 .set-tick").is_empty() && a.all("#yes-picks").is_empty()
    });
    a.run(300.0);
    if a.all(".device-keeps").is_empty() {
        a.press("[id^=\"phone-\"]");
        a.run(300.0);
    }
    // It said "4 passwords" before. That was how many went the last time, and so it was less than it has as soon as something
    // went twice, and nothing at all in a window that did not send them. So it names no number any more.
    assert_eq!(a.says(".device-keeps"), "It has passwords from this computer and keeps them");
}

/// The engine here began anew while the question stood there, or it asks once more, and now it is another computer that
/// asks. What goes is for the computer whose name one reads at the yes, and it opens for no other.
#[test]
fn a_yes_is_for_the_computer_that_the_question_names() {
    for anew in [true, false] {
        let mut s = alone(Screen::new());
        saves(&mut s, &ALL);
        let all = [wants("Office PC"), wants("Studio")];
        asked(&mut s, &all[0].1);
        if anew {
            bye(&mut s, HERE);
        }
        asked(&mut s, &all[1].1);
        let named = s.says(".yes-title");
        s.press("#yes");
        s.run(300.0);
        let (_, id, sealed) = went(&s).pop().expect("they went");
        let (key, ask) = all.into_iter().find(|it| it.1.id == id).unwrap();
        assert!(named.contains(&ask.name), "one reads \"{named}\", and they went to {}", ask.name);
        assert_eq!(key.opens(&sealed).unwrap().len(), ALL.len());
        assert_eq!(s.all("#yes-picks").len(), 1, "and no other question waits behind it");
    }
}

/// What an engine asked goes with it: a yes to that would find nobody. Another computer that goes away takes nothing along.
#[test]
fn a_question_goes_with_the_engine_that_asked_it_and_nobody_said_no() {
    let mut s = Screen::new();
    saves(&mut s, &ALL);
    asked(&mut s, &wants("Office PC").1);
    bye(&mut s, NOBODY);
    assert_eq!(s.all("#yes-picks").len(), 1);
    bye(&mut s, HERE);
    assert!(s.all("#yes-picks").is_empty(), "{}", s.text());
    assert!(said(&s).is_empty(), "{:?}", said(&s));
}

/// Its line broke for a moment and is made anew. What that computer has stays in sight, so that nothing jumps under the
/// pointer. Once it is away it has no line there.
#[test]
fn what_a_computer_has_stays_in_sight_while_its_line_is_made_anew() {
    let (_a, b) = two();
    let mut b = alone(b);
    let own = b.window.nova.desk.own_computers().into_iter();
    let there = own.filter_map(|(_, it)| it.road.map(str::to_owned)).find(|it| *it != HERE).expect("the Desk");
    let says = |s: &Screen| crossing::lines(&s.window.nova).into_iter().map(|it| it.says).collect::<Vec<_>>();
    assert_eq!(says(&b), ["4 passwords"]);
    b.window.nova.hear(&there, vec![Down::Bye { words: nova_model::COMING.into() }]);
    assert_eq!(says(&b), ["4 passwords"], "its line is made anew");
    b.window.nova.hear(&there, vec![Down::Bye { words: nova_model::AWAY.into() }]);
    assert_eq!(says(&b), [""; 0], "it is away");
}

/// One more, kept at the Desk when the others had come.
const NEW: (&str, &str, &str) = ("https://cake.example", "ada", "made-up-5");

/// The yes at the Desk, and they are here.
fn come(a: &mut Screen, b: &mut Screen) {
    a.press("#yes");
    both(a, b, "they came", |a, b| !b.all("#set-over-0 .set-tick").is_empty() && a.all("#yes-picks").is_empty());
}

/// The sheet is closed, and the person is where nothing of it stands. A new tab has the same line on its first page.
fn goes_away(s: &mut Screen) {
    if !s.all(LINE).is_empty() {
        s.key(stencil_ui::Key::Escape, Default::default());
        s.run(300.0);
    }
    s.press("#control");
    s.run(300.0);
    assert!(!s.text().contains("From Desk"), "{}", s.text());
}

/// Comes to Connections from there, and waits until the Desk has said what it has.
fn visits(a: &mut Screen, b: &mut Screen) {
    b.press("#connections");
    b.run(64.0);
    b.home();
    both(a, b, "what the Desk has", |_, b| !crossing::counts(&b.window.nova));
    b.run(300.0);
}

/// What is offered there at a new visit, or nothing.
fn offers(a: &mut Screen, b: &mut Screen) -> String {
    goes_away(b);
    visits(a, b);
    if b.all("#over-0").is_empty() { String::new() } else { b.says(".shop-over") }
}

/// What came is no news, and neither is what the person left out at the Desk or has forgotten since, here or there. A site that
/// cannot be read for a moment brings nothing back. Only what was kept there after that is offered, and the question at the Desk
/// is about that alone.
#[test]
fn only_what_is_new_at_the_other_computer_is_offered_again() {
    let mut keys = None;
    let (mut a, mut b) = two_of(|a| keys = Some(shuts(a, &ALL, &[])));
    let shut =
        |all: &[&'static str]| *keys.as_ref().unwrap().1.lock().unwrap() = (!all.is_empty()).then(|| all.to_vec());
    shut(&[]);
    b.press(LINE);
    both(&mut a, &mut b, "how many there are", |_, b| b.says(LINE).contains("4 passwords"));
    asks(&mut a, &mut b);
    a.press("#yes-pick-0-0");
    come(&mut a, &mut b);
    assert!(b.says(LINE).contains("3 passwords"), "{}", b.says(LINE));
    assert_eq!(offers(&mut a, &mut b), "", "one was left out, and the others came");
    signed::forget(&mut b.window.nova, ALL[1].0, ALL[1].1);
    assert_eq!(offers(&mut a, &mut b), "", "one is forgotten here");
    shut(&[ALL[3].0]);
    assert_eq!(offers(&mut a, &mut b), "", "one cannot be read there for a moment");
    shut(&[]);
    assert_eq!(offers(&mut a, &mut b), "", "and now it can");
    signed::forget(&mut a.window.nova, ALL[0].0, ALL[0].1);
    assert_eq!(offers(&mut a, &mut b), "", "one is forgotten there");

    saves(&mut a, &[NEW]);
    let says = offers(&mut a, &mut b);
    assert!(says.contains("From Desk: 1 new password"), "{says}");
    b.press("#over-0");
    both(&mut a, &mut b, "the question", |a, _| !a.all("#yes-picks").is_empty());
    a.run(400.0);
    assert_eq!((a.says("#yes"), a.each(PICKS)), ("Send 1".into(), vec!["cake.example".to_owned()]));
    a.press("#yes");
    both(&mut a, &mut b, "it came", |_, b| b.all("#over-0").is_empty());
    assert!(b.says(".shop-over").contains("From Desk: 1 password"), "{}", b.says(".shop"));
    assert_eq!(has(&mut b, NEW.0, NEW.1).as_deref(), Some(NEW.2));
    assert_eq!(offers(&mut a, &mut b), "");
}

/// Whoever wants all of them once more finds the line with its tick in "Set up this computer". What they left out before is in
/// the question too. It has no tick there, so that nobody gives it by mistake.
#[test]
fn a_press_on_the_line_that_has_its_tick_asks_for_all_of_them() {
    let (mut a, mut b) = two();
    asks(&mut a, &mut b);
    a.press("#yes-pick-0-0");
    come(&mut a, &mut b);
    goes_away(&mut b);
    visits(&mut a, &mut b);
    b.adds("#setup-here");
    b.run(300.0);
    assert!(
        b.says(LINE).contains("No new passwords") && !b.all("#set-over-0 .set-tick").is_empty(),
        "{}",
        b.says(LINE)
    );
    asks(&mut a, &mut b);
    assert_eq!(a.says("#yes"), "Send 3");
    a.press("#yes-pick-0-0");
    a.run(32.0);
    assert_eq!(a.says("#yes"), "Send 4");
    a.press("#yes");
    both(&mut a, &mut b, "it came", |_, b| b.says(LINE).contains("1 password"));
    assert_eq!(has(&mut b, ALL[2].0, ALL[2].1).as_deref(), Some(ALL[2].2));
}

/// The same is saved at both, and nothing ever went from one to the other. Then nobody has to bring anything over.
#[test]
fn what_is_saved_at_both_computers_is_not_offered() {
    let (mut a, mut b) = two_of(|a| saves(a, &ALL));
    saves(&mut b, &ALL);
    assert_eq!(offers(&mut a, &mut b), "");
    b.adds("#setup-here");
    b.run(300.0);
    assert!(
        b.says(LINE).contains("No new passwords") && !b.all("#set-over-0 .set-tick").is_empty(),
        "{}",
        b.says(LINE)
    );
}

/// One more is kept at the Desk between the yes there and the moment in which they are here. It is new, whether the person looks
/// at how they come or went elsewhere meanwhile.
#[test]
fn what_is_kept_there_while_they_come_is_new() {
    for looks in [true, false] {
        let (mut a, mut b) = two();
        asks(&mut a, &mut b);
        if !looks {
            goes_away(&mut b);
        }
        a.press("#yes");
        saves(&mut a, &[NEW]);
        let gone = |a: &Screen| a.all("#yes-picks").is_empty();
        both(&mut a, &mut b, "they came", |a, b| gone(a) && !crossing::waits(&b.window.nova));
        assert!(has(&mut b, ALL[2].0, ALL[2].1).is_some());
        if looks {
            goes_away(&mut b);
        }
        visits(&mut a, &mut b);
        assert!(b.says(".shop-over").contains("From Desk: 1 new password"), "looks {looks}: {}", b.says(".shop"));
    }
}

/// The Desk cannot say what it has while its question stands there. They come all the same, and are not offered once more.
#[test]
fn what_came_is_known_also_when_the_desk_could_not_say_meanwhile_what_it_has() {
    let mut keys = None;
    let (mut a, mut b) = two_of(|a| keys = Some(shuts(a, &ALL, &[])));
    let keys = keys.unwrap();
    let error = keys.1.lock().unwrap().take();
    b.press(LINE);
    both(&mut a, &mut b, "how many there are", |_, b| b.says(LINE).contains("4 passwords"));
    asks(&mut a, &mut b);
    *keys.1.lock().unwrap() = error;
    goes_away(&mut b);
    b.press("#connections");
    b.run(64.0);
    b.home();
    both(&mut a, &mut b, "that it cannot be read", |_, b| !crossing::counts(&b.window.nova));
    keys.1.lock().unwrap().take();
    a.press("#yes");
    both(&mut a, &mut b, "they came", |_, b| !crossing::waits(&b.window.nova));
    assert!(has(&mut b, ALL[2].0, ALL[2].1).is_some());
    assert_eq!(offers(&mut a, &mut b), "");
}

/// What had no room here is still to come, and it alone is asked for.
#[test]
fn what_had_no_room_here_stays_on_offer() {
    let (mut a, mut b) = two();
    web(&mut b.window.nova).signed.logins = Some(Logins::new(Arc::new(Narrow::default())));
    asks(&mut a, &mut b);
    come(&mut a, &mut b);
    assert!(b.says(LINE).contains("2 passwords, 2 couldn't be saved"), "{}", b.says(LINE));
    for _ in 0..2 {
        let says = offers(&mut a, &mut b);
        assert!(says.contains("From Desk: 2 new passwords"), "{says}");
    }
    b.press("#over-0");
    both(&mut a, &mut b, "the question", |a, _| !a.all("#yes-picks").is_empty());
    a.run(400.0);
    assert_eq!((a.says("#yes"), a.each(PICKS)), ("Send 2".into(), vec!["bread.example".to_owned(); 2]));
}

/// The system still asks in this window when the other one of this computer brings them. Then there is nothing left to ask the
/// Desk for, and no question comes up there with what is here already.
#[test]
fn what_the_other_window_brought_meanwhile_is_not_asked_for_again() {
    let (mut a, mut b) = two();
    let mut other = b.second();
    crate::over::larges::there_are(&[&b.window.nova, &other.window.nova]);
    web(&mut b.window.nova).signed.hello_stands = Some(vec![]);
    b.press(LINE);
    b.run(64.0);
    visits(&mut a, &mut other);
    can_lock(&mut other);
    other.press("#over-0");
    both(&mut a, &mut other, "the question", |a, _| !a.all("#yes-picks").is_empty());
    a.run(400.0);
    a.press("#yes");
    both(&mut a, &mut other, "they came", |_, other| !crossing::waits(&other.window.nova));
    b.run(64.0);
    for says in web(&mut b.window.nova).signed.hello_stands.take().unwrap() {
        says(&mut b.window.nova, opens());
    }
    b.run(300.0);
    assert_eq!(brings(&b), 0, "{}", b.says(LINE));
    assert!(b.says(LINE).contains("No new passwords"), "{}", b.says(LINE));
}

/// The only new one is forgotten at the Desk between the count and the press. Nobody is asked there, and the line says what is so
/// now: not that the Desk has none, and not the same press again.
#[test]
fn a_new_one_that_is_gone_before_the_press_is_no_error() {
    let (mut a, mut b) = two();
    asks(&mut a, &mut b);
    come(&mut a, &mut b);
    saves(&mut a, &[NEW]);
    let says = offers(&mut a, &mut b);
    assert!(says.contains("From Desk: 1 new password"), "{says}");
    signed::forget(&mut a.window.nova, NEW.0, NEW.1);
    b.press("#over-0");
    both(&mut a, &mut b, "that it is gone", |_, b| !crossing::waits(&b.window.nova) && b.all("#over-0").is_empty());
    assert!(a.all("#yes-picks").is_empty() && !b.text().contains("No passwords are saved"), "{}", b.says(".shop"));
    b.adds("#setup-here");
    b.run(300.0);
    assert!(b.says(LINE).contains("No new passwords"), "{}", b.says(LINE));
}

/// It could be read when they were counted, and not when they went. Nobody left it out, so it is still to come.
#[test]
fn a_site_that_could_not_be_read_when_the_others_went_is_still_to_come() {
    let mut keys = None;
    let (mut a, mut b) = two_of(|a| keys = Some(shuts(a, &ALL, &[])));
    let keys = keys.unwrap();
    keys.1.lock().unwrap().take();
    b.press(LINE);
    both(&mut a, &mut b, "how many there are", |_, b| b.says(LINE).contains("4 passwords"));
    *keys.1.lock().unwrap() = Some(vec![ALL[2].0]);
    asks(&mut a, &mut b);
    come(&mut a, &mut b);
    assert_eq!(offers(&mut a, &mut b), "", "nobody can read it over there");
    keys.1.lock().unwrap().take();
    for _ in 0..2 {
        let says = offers(&mut a, &mut b);
        assert!(says.contains("From Desk: 1 new password"), "{says}");
    }
    assert!(has(&mut b, ALL[2].0, ALL[2].1).is_none());
}

/// A Nova from before says only how many it has. Its line is as it was, and all are asked for.
#[test]
fn of_an_older_nova_one_hears_how_many_it_has() {
    let (_a, b) = two();
    let mut b = alone(b);
    goes_away(&mut b);
    b.press("#connections");
    b.run(64.0);
    b.home();
    let count = |it: &(u64, AskPasswords)| matches!(it.1, AskPasswords::Count { .. });
    let (id, _) = said(&b).into_iter().rfind(count).expect("it asks");
    b.window.nova.hear(HERE, vec![Down::Got { id, got: Ok(Got::Passwords(GotPasswords::Count(7))) }]);
    b.run(300.0);
    assert!(b.says(".shop-over").contains("From Desk: 7 passwords"), "{}", b.says(".shop"));
    can_lock(&mut b);
    b.press("#over-0");
    b.run(300.0);
    let Some((_, AskPasswords::Bring { wish, .. })) = said(&b).pop() else { panic!("{:?}", said(&b)) };
    assert!(wish.only.is_empty());
}

/// Two windows hear in the same moment what was left out, each for another computer. None of them writes over what the other
/// one knows, and a new start knows both.
#[test]
fn what_was_left_out_is_known_in_every_window() {
    let (mut one, mut other, keys) = windows();
    saves(&mut one, &ALL);
    hear_each_other(&mut one, &mut other);
    for s in [&mut one, &mut other] {
        s.window.nova.by_its_windows();
    }
    crate::over::larges::there_are(&[&one.window.nova, &other.window.nova]);
    for (s, name) in [(&mut one, "Office PC"), (&mut other, "Studio")] {
        asked(s, &wants(name).1);
        s.press("#yes-pick-0-0");
        s.press("#yes");
        s.run(300.0);
    }
    for s in [&mut one, &mut other] {
        let (no, ..) = went(s).pop().expect("they went");
        s.window.nova.hear(HERE, vec![Down::Got { id: no, got: Ok(Got::Passwords(GotPasswords::Heard)) }]);
    }
    hear_each_other(&mut one, &mut other);
    let gives = |s: &mut Screen| {
        s.run(1500.0);
        ["Office PC", "Studio", "Laptop"].map(|name| {
            asked(s, &wants(name).1);
            let says = s.says("#yes");
            s.press("#yes-no");
            s.run(600.0);
            says
        })
    };
    let all = ["Send 3", "Send 3", "Send 4"];
    assert_eq!(gives(&mut one), all);
    assert_eq!(gives(&mut other), all);
    drop(other);
    let mut one = alone(one.again());
    web(&mut one.window.nova).signed.logins = Some(Logins::new(keys));
    assert_eq!(gives(&mut one), all, "also after Nova was closed");
}

/// What came is known in the other window, and after a new start.
#[test]
fn that_they_came_is_known_in_every_window() {
    let (mut a, mut b) = two();
    let mut other = b.second();
    crate::over::larges::there_are(&[&b.window.nova, &other.window.nova]);
    asks(&mut a, &mut b);
    come(&mut a, &mut b);
    b.run(64.0);
    other.run(64.0);
    visits(&mut a, &mut other);
    assert!(other.all("#over-0").is_empty(), "the other window: {}", other.says(".shop"));
    drop(other);
    let mut b = b.again();
    b.until("the Desk again", |s| s.window.nova.roads().len() == 2);
    b.run(300.0);
    visits(&mut a, &mut b);
    assert!(b.all("#over-0").is_empty(), "after a new start: {}", b.says(".shop"));
}

/// The engine did not say yet that it took them, and the next computer asks. Each has its own end.
#[test]
fn what_went_comes_to_its_end_while_the_next_one_asks() {
    let mut s = alone(Screen::new());
    saves(&mut s, &ALL);
    asked(&mut s, &wants("Office PC").1);
    s.press("#yes");
    s.run(300.0);
    let (no, ..) = went(&s).pop().expect("they went");
    asked(&mut s, &wants("Studio").1);
    took(&mut s, no);
    assert_eq!(s.says(".yes-title"), "Send your passwords to Studio?");
    let keeps = |of: &str| crossing::keeps(&s.window.nova, of).is_some();
    assert!(keeps("Office PC") && !keeps("Studio"));
}

/// The line to the engine broke while they were on their way. Nobody knows whether they came, so nobody says that they did
/// not: who removes that computer hears that it may keep them.
#[test]
fn a_computer_that_may_have_got_them_counts_as_one_that_has_them() {
    for breaks in [true, false] {
        let mut s = alone(Screen::new());
        saves(&mut s, &ALL);
        asked(&mut s, &wants("Office PC").1);
        s.press("#yes");
        s.run(300.0);
        let (no, ..) = went(&s).pop().expect("they went");
        if breaks {
            bye(&mut s, HERE);
        }
        let late = nova_model::No { code: nova_model::NoCode::Missing, words: "This request has expired.".into() };
        s.window.nova.hear(HERE, vec![Down::Got { id: no, got: Err(late) }]);
        s.run(300.0);
        assert!(s.text().contains("The request expired."), "{}", s.text());
        assert_eq!(crossing::keeps(&s.window.nova, "Office PC").is_some(), breaks);
    }
}

/// Windows Hello or Touch ID asks here first, so that what comes can be sealed. As long as that question stands there the
/// same press takes it back, and one more begins again behind the same question.
#[test]
fn while_the_system_asks_here_a_second_press_takes_it_back() {
    let (mut a, mut b) = two();
    let stands = |s: &mut Screen| web(&mut s.window.nova).signed.hello_stands = Some(vec![]);
    let answers = |s: &mut Screen, says: Hello| {
        let mut all = web(&mut s.window.nova).signed.hello_stands.take().unwrap();
        assert_eq!(all.len(), 1, "the system asks once");
        all.pop().unwrap()(&mut s.window.nova, says);
        s.run(64.0);
    };
    let press = |s: &mut Screen| {
        s.press(LINE);
        s.run(64.0);
        s.says(LINE)
    };
    stands(&mut b);
    let says = press(&mut b);
    assert!(says.contains("Cancel") && !says.contains("Try again"), "{says}");
    let says = press(&mut b);
    assert!(says.contains("4 passwords") && says.contains("Import"), "{says}");
    // The answer comes after that. It was a no, and nobody wants to know any more.
    answers(&mut b, Hello::Closed);
    let says = b.says(LINE);
    assert!(says.contains("4 passwords") && says.contains("Import"), "{says}");

    stands(&mut b);
    for end in ["Cancel", "Import", "Cancel"] {
        let says = press(&mut b);
        assert!(says.contains(end) && !says.contains("Try again"), "{end}: {says}");
    }
    assert_eq!(brings(&b), 0, "nobody is asked before that");
    answers(&mut b, opens());
    both(&mut a, &mut b, "the question", |a, _| !a.all("#yes-picks").is_empty());
    assert_eq!(brings(&b), 1);
}

/// Whether this computer has Windows Hello is a question to the system as well. No answer to it is no yes: anybody may sit
/// there. A computer that has none says so, and there the press is all that can be asked for.
#[test]
fn no_password_goes_while_the_system_does_not_say_whether_it_can_ask() {
    let (mut a, mut b) = two();
    asks(&mut a, &mut b);
    hello(&mut a, [Hello::NoAnswer]);
    a.press("#yes");
    a.run(300.0);
    assert!(went(&a).is_empty(), "they went");
    assert!(a.says(".yes-line.wrong").contains("didn't confirm, so nothing was sent"), "{}", a.text());
    assert!(nothing(&mut b));
    hello(&mut a, [Hello::NotThere]);
    a.press("#yes");
    both(&mut a, &mut b, "they came", |_, b| !b.all("#set-over-0 .set-tick").is_empty());
}

/// It takes only so much for one place, as the key store of Windows.
#[derive(Default)]
struct Narrow(signed::Memory);
impl Keys for Narrow {
    fn read(&self, of: &str) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, String> {
        self.0.read(of)
    }
    fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
        if of == ALL[0].0 { Err("It is full.".into()) } else { self.0.write(of, bytes) }
    }
    fn remove(&self, of: &str) -> Result<(), String> {
        self.0.remove(of)
    }
}

/// All others come, one sees how many did not, and what is there stands in the list of sites.
#[test]
fn a_site_that_the_key_store_does_not_take_keeps_no_other_from_coming() {
    let (mut a, mut b) = two();
    web(&mut b.window.nova).signed.logins = Some(Logins::new(Arc::new(Narrow::default())));
    asks(&mut a, &mut b);
    a.press("#yes");
    both(&mut a, &mut b, "how it ended", |_, b| !b.says(LINE).contains("Approve on Desk"));
    assert!(b.says(LINE).contains("2 passwords, 2 couldn't be saved"), "{}", b.says(LINE));
    let there = |s: &mut Screen| ALL.map(|it| has(s, it.0, it.1).is_some());
    assert_eq!(there(&mut b), [false, false, true, true]);
    let sites: Vec<_> = signed::sites(&b.window.nova).into_iter().map(|it| it.site).collect();
    assert_eq!(sites, ["bank.example", "mail.example"]);
}

/// A key store that gives an error: for all, or for these places.
#[derive(Default)]
struct Shut(signed::Memory, Mutex<Option<Vec<&'static str>>>);
impl Keys for Shut {
    fn read(&self, of: &str) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, String> {
        let shut = self.1.lock().unwrap().as_ref().is_some_and(|it| it.is_empty() || it.contains(&of));
        if shut { Err("No response.".into()) } else { self.0.read(of) }
    }
    fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
        self.0.write(of, bytes)
    }
    fn remove(&self, of: &str) -> Result<(), String> {
        self.0.remove(of)
    }
}

fn shuts(s: &mut Screen, all: &[(&str, &str, &str)], places: &[&'static str]) -> Arc<Shut> {
    let keys = Arc::new(Shut::default());
    web(&mut s.window.nova).signed.logins = Some(Logins::new(keys.clone()));
    saves(s, all);
    *keys.1.lock().unwrap() = Some(places.to_vec());
    keys
}

/// An error is not "none". Whoever asks hears it, and can try again.
#[test]
fn a_key_store_that_cannot_be_read_is_not_one_without_passwords() {
    let mut keys = None;
    let (mut a, mut b) = two_of(|a| keys = Some(shuts(a, &ALL, &[])));
    let keys = keys.unwrap();
    both(&mut a, &mut b, "what it has", |_, b| b.says(LINE).contains("passwords"));
    let wrong = |b: &Screen| {
        let says = b.says(LINE);
        assert!(says.contains("Couldn't read the passwords on Desk") && says.contains("Try again"), "{says}");
    };
    wrong(&b);
    let opens = keys.1.lock().unwrap().take();
    b.press(LINE);
    both(&mut a, &mut b, "how many there are", |_, b| b.says(LINE).contains("4 passwords"));
    // It was well when they were counted, and is not when they are to go.
    *keys.1.lock().unwrap() = opens;
    can_lock(&mut b);
    b.press(LINE);
    both(&mut a, &mut b, "how it ended", |_, b| b.says(LINE).contains("Try again"));
    wrong(&b);
    assert!(a.all("#yes-picks").is_empty() && nothing(&mut b));
    keys.1.lock().unwrap().take();
    asks(&mut a, &mut b);
    assert_eq!(a.says("#yes"), "Send 4");
}

/// One place that cannot be read keeps no other from going, and who says yes sees that it is missing, each time.
#[test]
fn the_question_says_how_many_sites_could_not_be_read_and_the_others_go() {
    let (mut a, mut b) = two_of(|a| _ = shuts(a, &ALL, &["https://bank.example"]));
    both(&mut a, &mut b, "how many there are", |_, b| b.says(LINE).contains("3 passwords"));
    asks(&mut a, &mut b);
    assert_eq!(a.says("#yes"), "Send 3");
    assert!(a.says(".yes-line").contains("1 site couldn't be read"), "{}", a.says(".yes-line"));
    hello(&mut a, [Hello::Closed, opens()]);
    a.press("#yes");
    a.run(300.0);
    let says = a.says(".yes-line.wrong");
    assert!(says.contains("nothing was sent") && says.contains("1 site couldn't be read"), "{says}");
    a.press("#yes");
    both(&mut a, &mut b, "they came", |_, b| !b.all("#set-over-0 .set-tick").is_empty());
    assert!(b.says(LINE).contains("3 passwords"), "{}", b.says(LINE));
    assert_eq!(ALL.map(|it| has(&mut b, it.0, it.1).is_some()), [true, true, false, true]);
}

/// The person says yes in whichever window is in front, so each knows what any of them kept, also one that is closed now.
#[test]
fn every_window_asks_for_all_that_any_window_kept() {
    let mut one = Screen::new();
    // One from before this was so: only it knows of that place.
    let own = one.window.nova.data.join("window-2");
    std::fs::create_dir_all(&own).unwrap();
    let site = r#"[{"site":"mail.example","address":"https://mail.example","marks":[],"signed":false,"doors":["https://mail.example"]}]"#;
    std::fs::write(own.join(signed::PIECE), site).unwrap();
    let mut other = one.second();
    crate::over::larges::there_are(&[&one.window.nova, &other.window.nova]);
    let keys = signed::logins(&mut one.window.nova);
    web(&mut other.window.nova).signed.logins = Some(keys.clone());
    let new =
        |it: &(&str, &str, &str)| Login { origin: it.0.into(), name: it.1.into(), secret: Secret::new(it.2.into()) };
    keys.keep_all(ALL[3..].iter().map(new).collect(), false).unwrap();
    saves(&mut one, &ALL[..2]);
    saves(&mut other, &ALL[2..3]);
    hear_each_other(&mut one, &mut other);
    for s in [&mut one, &mut other] {
        // Only now: what this cuts off is also what the other window says.
        s.window.nova.by_itself();
        asked(s, &wants("Office PC").1);
        assert_eq!(s.says("#yes"), "Send 4");
    }
    drop(other);
    let mut one = alone(one.again());
    web(&mut one.window.nova).signed.logins = Some(keys);
    asked(&mut one, &wants("Office PC").1);
    assert_eq!(one.says("#yes"), "Send 4", "also after Nova was closed");
}

/// Two large windows of this computer over one key store.
fn windows() -> (Screen, Screen, Arc<Shut>) {
    let mut one = Screen::new();
    let mut other = one.second();
    crate::over::larges::there_are(&[&one.window.nova, &other.window.nova]);
    let keys = Arc::new(Shut::default());
    let all = Logins::new(keys.clone());
    for s in [&mut one, &mut other] {
        web(&mut s.window.nova).signed.logins = Some(all.clone());
    }
    (one, other, keys)
}

fn hear_each_other(one: &mut Screen, other: &mut Screen) {
    for _ in 0..4 {
        one.run(64.0);
        other.run(64.0);
    }
}

/// What one forgets is gone, also as a name in a list and in a file, whichever window did it and whatever the other one kept
/// in that very moment. Where the key store does not answer nobody says that it is gone.
#[test]
fn the_name_of_a_site_goes_with_the_last_password_there() {
    const BREAD: &str = ALL[0].0;
    let (mut one, mut other, keys) = windows();
    saves(&mut one, &[ALL[0], ALL[1], ALL[3]]);
    hear_each_other(&mut one, &mut other);
    signed::forget(&mut one.window.nova, BREAD, "ada");
    hear_each_other(&mut one, &mut other);
    for s in [&one, &other] {
        assert_eq!(signed::kept_doors(&s.window.nova), [BREAD, ALL[3].0], "one more signs in there");
    }
    // Both at once: neither heard of the other so far.
    signed::forget(&mut one.window.nova, BREAD, "bob");
    saves(&mut other, &ALL[2..3]);
    hear_each_other(&mut one, &mut other);
    for s in [&one, &other] {
        assert_eq!(signed::kept_doors(&s.window.nova), [ALL[2].0, ALL[3].0]);
        assert!(signed::sites(&s.window.nova).iter().all(|it| it.site != "bread.example"));
    }
    // The other way round: the one that forgets is not the one that kept it.
    signed::forget(&mut other.window.nova, ALL[3].0, "ada");
    hear_each_other(&mut one, &mut other);
    // It cannot be read, so it may be there.
    *keys.1.lock().unwrap() = Some(vec![ALL[2].0]);
    signed::kept_too(&mut other.window.nova, b"[false,[]]");
    for s in [&one, &other] {
        assert_eq!(signed::kept_doors(&s.window.nova), [ALL[2].0]);
    }
    let file = one.window.nova.data.join("window").join(nova_desk::DOORS);
    drop(other);
    let one = one.again();
    let says = std::fs::read_to_string(file).unwrap();
    assert!(says.contains("bank.example") && !says.contains("bread") && !says.contains("mail"), "{says}");
    assert_eq!(signed::kept_doors(&one.window.nova), [ALL[2].0]);
}

/// While nothing could seal, one window kept something. The first yes to Windows Hello seals it, whichever window asks.
#[test]
fn hello_seals_what_any_window_kept() {
    let (mut one, mut other, keys) = windows();
    saves(&mut one, &ALL[..1]);
    hear_each_other(&mut one, &mut other);
    let open = || {
        let bytes = keys.read(ALL[0].0).unwrap().unwrap();
        bytes.windows(8).any(|it| it == b"made-up-")
    };
    assert!(open(), "nobody was asked so far");
    hello(&mut other, [opens()]);
    signed::sealing(&mut other.window.nova, |_| ());
    other.until("it is locked", |_| !open());
}

/// Where the passwords come to: whether they can be sealed here is a question to the system. No answer to it is no "there is
/// none", or they would lie open on a computer that has one. It does not matter who asked before and heard nothing.
#[test]
fn nothing_is_kept_while_the_system_does_not_say_whether_it_can_seal() {
    for before in 0..3 {
        let (mut a, mut b) = two();
        match before {
            0 => {}
            1 => web(&mut b.window.nova).signed.has(None),
            _ => {
                hello(&mut b, [Hello::NoAnswer]);
                signed::sealing(&mut b.window.nova, |_| ());
            }
        }
        hello(&mut b, [Hello::NoAnswer]);
        b.press(LINE);
        b.run(300.0);
        let says = b.says(LINE);
        assert!(says.contains("nothing was saved") && says.contains("Try again"), "{before}: {says}");
        assert_eq!(brings(&b), 0, "nobody is asked for what could not be kept");
        hello(&mut b, [opens()]);
        asks(&mut a, &mut b);
        a.press("#yes");
        both(&mut a, &mut b, "they came", |_, b| !b.all("#set-over-0 .set-tick").is_empty());
        assert!(signed::logins(&mut b.window.nova).can_seal());
    }
}

/// What comes from another computer never lies open here, and that is said before anybody there is asked.
#[test]
fn nothing_comes_to_a_computer_that_cannot_lock_it() {
    let (_a, mut b) = two();
    hello(&mut b, [Hello::NotThere]);
    b.press(LINE);
    b.run(300.0);
    assert!(b.says(LINE).contains("can't lock passwords, so nothing was imported"), "{}", b.says(LINE));
    assert_eq!(brings(&b), 0);
    assert!(nothing(&mut b));
}

/// Another window may know of some, and that is where the person may sit. So it is no no, and nobody sees a question here.
#[test]
fn a_window_that_knows_of_no_password_answers_for_nobody() {
    let mut s = Screen::new();
    let (_, ask) = wants("Office PC");
    asked(&mut s, &ask);
    assert!(s.all("#yes-picks").is_empty());
    let said: Vec<_> = said(&s).into_iter().map(|it| it.1).collect();
    assert_eq!(said, [AskPasswords::Says { id: ask.id, gives: Some(Gives::Count(0)) }]);
}

/// Whoever removes a computer does it in any window, and perhaps after a new start. It is said without a number: what went at
/// one time is less than what it has.
#[test]
fn that_a_computer_got_some_is_known_in_every_window() {
    let mut one = Screen::new();
    let mut other = alone(one.second());
    crate::over::larges::there_are(&[&one.window.nova, &other.window.nova]);
    saves(&mut other, &ALL);
    asked(&mut other, &wants("Office PC").1);
    other.press("#yes");
    other.run(300.0);
    let (no, ..) = went(&other).pop().expect("they went");
    took(&mut other, no);
    one.run(64.0);
    let keeps = |s: &Screen| crossing::keeps(&s.window.nova, "Office PC");
    let says = Some("It has passwords from this computer and keeps them".to_owned());
    assert_eq!((keeps(&one), keeps(&other)), (says.clone(), says.clone()));
    drop(other);
    assert_eq!(keeps(&one.again()), says, "also after Nova was closed");
}

/// Only the engine of this very computer can ask, and take a question back. A window here is linked with other engines too.
#[test]
fn a_question_that_comes_from_another_computer_by_itself_is_none() {
    let mut s = Screen::new();
    saves(&mut s, &ALL);
    let wish = Some(Wish { id: Uuid::new_v4(), lock: "AAAA".into(), only: vec![] });
    let ask = PasswordsAsk { id: Uuid::new_v4(), device: "one".into(), name: "Office PC".into(), wish, which: false };
    s.window.nova.hear(NOBODY, vec![Down::Passwords(ask.clone())]);
    s.run(300.0);
    assert!(s.all("#yes-picks").is_empty(), "{}", s.text());
    s.window.nova.hear(HERE, vec![Down::Passwords(ask.clone())]);
    s.run(300.0);
    assert_eq!(s.says(".yes-title"), "Send your passwords to Office PC?");
    s.window.nova.hear(NOBODY, vec![Down::PageCut { id: ask.id }]);
    s.run(300.0);
    assert_eq!(s.all("#yes-picks").len(), 1);
    s.window.nova.hear(HERE, vec![Down::PageCut { id: ask.id }]);
    s.run(600.0);
    assert!(s.all("#yes-picks").is_empty(), "nobody waits any more");
}

/// The question names one address. Whatever else the same request wants stays here, and is not among those to pick.
#[test]
fn a_request_for_several_addresses_gets_only_the_one_in_the_question() {
    let mut s = Screen::new();
    let all = [
        ("https://bread.example", "ada", "one"),
        ("https://bread.example", "bob", "two"),
        ("https://cake.example", "eve", "three"),
    ];
    saves(&mut s, &all);
    let only = ["https://bread.example", "https://cake.example"];
    let only = only.map(|it| nova_pages::mark_of_one("one", it, None)).into();
    let wish = Some(Wish { id: Uuid::new_v4(), lock: "AAAA".into(), only });
    let ask = PasswordsAsk { id: Uuid::new_v4(), device: "one".into(), name: "Office PC".into(), wish, which: false };
    s.window.nova.hear(HERE, vec![Down::Passwords(ask)]);
    s.run(300.0);
    assert_eq!(s.says(".yes-title"), "Send your password for bread.example to Office PC?");
    assert_eq!(s.each(PICKS), ["ada", "bob"]);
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
    let wish = Some(Wish { id: Uuid::new_v4(), lock: "AAAA".into(), only: vec![] });
    let ask = PasswordsAsk { id: Uuid::new_v4(), device: "one".into(), name: "Office PC".into(), wish, which: false };
    s.window.nova.hear(HERE, vec![Down::Passwords(ask)]);
    s.run(300.0);
    assert_eq!(s.says("#yes"), "Send 185");
    let mut seen = s.each("[id^=\"yes-pick-\"] .yes-pick-name");
    seen.sort();
    assert_eq!(seen, ["mail.proton.me", "my-bank.example", "web.de", "www.paypal.com"]);
    assert!(s.says("#yes-group-1").contains("181"), "{}", s.says("#yes-picks"));
    let ends: Vec<_> = s.all(".yes-many").into_iter().map(|it| s.rect(it)).map(|it| it[0] + it[2]).collect();
    assert!(ends.len() == 2 && (ends[0] - ends[1]).abs() < 0.5, "the numbers stand under each other: {ends:?}");
    // A key that nobody can seal for gets nothing, and the reason stands there.
    s.press("#yes");
    s.run(300.0);
    assert!(
        s.says(".yes-line.wrong").contains("Nova didn't understand the request. Update Nova on that computer."),
        "{}",
        s.text()
    );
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
        s.leaves();
        s.run(400.0);
    }
    both(&mut a, &mut b, "how many there are", |_, b| b.says("#whole-card").contains("184 passwords"));
    (a, b, makers)
}

/// All that is new at the Desk is one line with one press. What else it has comes at once, and for the passwords the Desk asks.
#[test]
fn one_press_brings_the_passwords_and_all_else_that_is_new_there() {
    let (mut a, mut b) = two_of(|a| {
        saves(a, &ALL);
        cookbook::put(&a.window.nova.data, "stock", "Count what is left.");
    });
    both(&mut a, &mut b, "all of it", |_, b| b.says(OFFERS).contains("stock and 4 passwords"));
    assert_eq!(b.all("[id^=set-over-]").len(), 1);
    can_lock(&mut b);
    b.press(LINE);
    both(&mut a, &mut b, "the question there", |a, _| !a.all("#yes-picks").is_empty());
    both(&mut a, &mut b, "the skill", |_, b| b.says(LINE).contains("Imported stock"));
    assert!(b.says("#set-over-1").contains("Approve on Desk"), "{}", b.text());
    // The line of what came is no button for anything here.
    b.press(LINE);
    b.run(900.0);
    b.press(LINE);
    b.run(300.0);
    assert!(b.window.nova.data.join(".agents/skills/stock/SKILL.md").exists());
    a.run(400.0);
    a.press("#yes");
    both(&mut a, &mut b, "they came", |a, b| {
        b.all("[id^=set-over-] .set-tick").len() == 2 && a.all("#yes-picks").is_empty()
    });
    assert_eq!(has(&mut b, ALL[2].0, ALL[2].1).as_deref(), Some(ALL[2].2));
    b.key(stencil_ui::Key::Escape, Default::default());
    b.run(300.0);

    // In Connections, where nothing of it is new now. One more there, and a skill, are one line again.
    goes_away(&mut b);
    saves(&mut a, &[NEW]);
    cookbook::put(&a.window.nova.data, "soup", "Cook for many.");
    b.press("#connections");
    b.home();
    both(&mut a, &mut b, "both", |_, b| b.text().contains("From Desk: soup and 1 new password"));
    b.press("#over-choose-0");
    b.run(500.0);
    assert_eq!((b.says("#yes-along"), b.says("#yes")), ("Also passwords".into(), "Import 1".into()));
    b.press("#yes-along");
    b.press("#yes");
    both(&mut a, &mut b, "the soup", |_, b| b.text().contains("Imported soup"));
    assert!(!b.text().contains("new password") && a.all("#yes-picks").is_empty(), "left out: {}", b.text());
}

/// "Leave them" is about what the list shows. Passwords that it does not name are offered as before.
#[test]
fn leaving_a_list_leaves_no_passwords_that_it_does_not_name() {
    let (mut a, mut b) = two_of(|a| {
        saves(a, &ALL);
        cookbook::put(&a.window.nova.data, "stock", "Count what is left.");
    });
    both(&mut a, &mut b, "all of it", |_, b| b.says(OFFERS).contains("stock and 4 passwords"));
    can_lock(&mut b);
    b.press(LINE);
    both(&mut a, &mut b, "the question there", |a, _| !a.all("#yes-picks").is_empty());
    both(&mut a, &mut b, "the skill", |_, b| b.says(LINE).contains("Imported stock"));
    // They read that it came. Nobody answered at the Desk so far, and something else is new there.
    b.run(2_000.0);
    goes_away(&mut b);
    cookbook::put(&a.window.nova.data, "soup", "Cook for many.");
    b.press("#connections");
    b.home();
    both(&mut a, &mut b, "the soup", |_, b| b.text().contains("From Desk: soup"));
    b.press("#over-choose-0");
    b.run(500.0);
    assert_eq!((b.all("#yes-along").len(), b.says("#yes-no")), (0, "Don't import".into()));
    b.press("#yes-no");
    b.run(500.0);
    a.run(400.0);
    a.press("#yes-no");
    both(&mut a, &mut b, "the no", |_, b| b.text().contains("Desk gave none"));
    assert_eq!(offers(&mut a, &mut b), "From Desk: 4 passwordsImport");
}

/// A line with the name of that computer alone says nothing where another one of it stands already.
#[test]
fn a_computer_that_has_not_said_how_many_it_has_stands_there_once() {
    let (mut a, mut b) = two_of(|a| cookbook::put(&a.window.nova.data, "stock", "Count what is left."));
    both(&mut a, &mut b, "the skill", |_, b| b.says(OFFERS).contains("stock"));
    *b.window.nova.my::<crossing::Crossing>() = Default::default();
    b.run(16.0);
    let all = b.each(".set-line");
    assert!(all.iter().all(|it| it != "From Desk"), "{all:?}");
    let says = |s: &Screen| s.each(".set-line").contains(&"From DeskNo passwords saved there".to_owned());
    both(&mut a, &mut b, "how many it has", |_, b| says(b));
}

#[test]
fn three_presses_bring_the_passwords_and_sign_in_to_all() {
    let (mut a, mut b, makers) = new_computer();
    assert_eq!(b.says("#over-0"), "Import");
    can_lock(&mut b);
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

/// `NOVA_PICTURES=<folder>`: what the other computer asks for one password, and for one of two.
#[test]
#[ignore = "takes pictures"]
fn pictures_of_one_password_for_another_computer() {
    const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (480.0, 800.0)];
    for look in ["night", "ultra"] {
        let (mut a, mut b) = two();
        a.window.nova.act(|d| _ = d.set("frame", look));
        for (name, file) in [(Some("ada"), "one"), (None, "one-of-two")] {
            let it = wants_one(&mut b, ALL[0].0, name);
            both(&mut a, &mut b, "the question", |a, _| !a.all("#yes-no").is_empty());
            a.shots(&format!("vault-5-gives-{file}-{look}"), &SIZES, 600.0);
            a.window.ui.set_viewport(1440.0, 900.0, 2.0);
            a.run(300.0);
            a.press("#yes-no");
            assert!(came(&mut a, &mut b, &it).is_err());
            a.run(1_000.0);
        }
    }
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
    b.adds("#setup-here");
    both(&mut a, &mut b, "how many there are", |_, b| b.says(LINE).contains("184 passwords"));
    b.shots("bring-2-sheet", &SIZES, 400.0);
    can_lock(&mut b);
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

/// What one sees when the key store there gives an error: for all, and for one site.
#[test]
#[ignore = "takes pictures"]
fn pictures_of_passwords_that_could_not_be_read() {
    const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (480.0, 800.0)];
    let mut keys = None;
    let (mut a, mut b) = two_of(|a| keys = Some(shuts(a, &ALL, &[])));
    let keys = keys.unwrap();
    for s in [&mut a, &mut b] {
        s.window.nova.act(|d| _ = d.set("frame", "night"));
        s.run(600.0);
    }
    both(&mut a, &mut b, "what it has", |_, b| b.says(LINE).contains("Couldn't read the passwords"));
    b.shots("unread-1-none-of-them", &SIZES, 400.0);
    b.window.ui.set_viewport(1440.0, 900.0, 2.0);
    b.run(300.0);
    *keys.1.lock().unwrap() = Some(vec!["https://bank.example"]);
    b.press(LINE);
    both(&mut a, &mut b, "how many there are", |_, b| b.says(LINE).contains("3 passwords"));
    asks(&mut a, &mut b);
    a.shots("unread-2-one-site", &SIZES, 600.0);
}

/// The three presses, each window in a film of its own with the same clock, to be laid side by side.
#[test]
#[ignore = "a film"]
fn film_of_the_three_presses() {
    let (a, mut b, makers) = new_computer();
    can_lock(&mut b);
    let mut a = Film::of("three-presses-there", a, "night", (720, 800), 2);
    let mut b = Film::of("three-presses-here", b, "night", (720, 800), 2);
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
