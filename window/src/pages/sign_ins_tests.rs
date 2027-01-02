//! The passwords and the sign-ins of another browser of this Mac, as a person brings them. The browser is made up, and what the
//! system and Nova's own engine say is said here: no test reaches the keychain or the store of a browser.

use std::path::PathBuf;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::mpsc::{Sender, channel};

use nova_pages::Secret;
use nova_pages::others::Login;
use nova_pages::signins::{Came, Named, No, SignIns, Took, Why};
use serde_json::json;
use stencil_ui::Key;

use super::look_tests::Film;
use super::set_up_tests::{PLAIN, begins, browser, folder_of, marked, opened};
use super::{seen, set_up, signed, web};
use crate::tests::Screen;
use nova_pages::Hello;

const DOOR: &str = "https://bread.example";

/// A Chrome with these people in it, of whom the last one used it last, and the switch is on.
fn begins_with(people: &[&str]) -> (Screen, PathBuf) {
    let (mut s, home) = begins(|home| {
        let own: Vec<_> = (0..people.len()).map(|n| format!("Profile {n}")).collect();
        let own: Vec<_> = own.iter().map(String::as_str).collect();
        browser(home, "Chrome", &own, &["https://bread.example/"], &["https://news.example/"]);
        let names: serde_json::Map<_, _> =
            own.iter().zip(people).map(|(own, name)| ((*own).to_owned(), json!({ "name": name }))).collect();
        let state = json!({ "profile": { "last_used": own.last(), "info_cache": names } });
        std::fs::write(folder_of(home, "Chrome").join("Local State"), state.to_string()).unwrap();
    });
    s.window.nova.act(|d| _ = d.set("brings", "on"));
    s.run(100.0);
    (s, home)
}

/// What that browser has, and what Nova's own engine took of it.
fn has(s: &mut Screen, sites: &[&str], logins: &[(&str, &str)]) {
    let logins = logins.iter().map(|(origin, name)| Login {
        origin: (*origin).into(),
        name: (*name).into(),
        secret: Secret::new("made-up-word".into()),
    });
    let theirs = SignIns { logins: logins.collect(), ..SignIns::default() };
    let came = |site: &&str| Came {
        site: (*site).into(),
        address: format!("https://{site}"),
        marks: vec!["auth_token".into()],
    };
    // One that was only visited is no sign-in.
    let seen = Came { site: "seen.example".into(), address: "https://seen.example".into(), marks: vec![] };
    let cookies = sites.iter().map(|site| cookie(site)).collect();
    let sites = sites.iter().map(came).chain([seen]).collect();
    let signs = &mut web(&mut s.window.nova).brings.signs;
    signs.theirs = Some(Box::new(|| Ok(theirs)));
    signs.took = Some(Took { sites, cookies, ..Took::default() });
}

fn cookie(host: &str) -> Named {
    [host, "/", "auth_token"].map(String::from)
}

/// Where the engine was asked to take one out again.
fn went_out(s: &Screen) -> Vec<&str> {
    seen(&s.window.nova).brings.signs.out.iter().map(|it| &*it[0]).collect()
}

/// While something is not set up the settings open there.
fn general(s: &mut Screen) {
    s.sheet("browser");
}

/// In the settings.
fn undone(s: &mut Screen) {
    let line = s.one("#undo-sign-ins");
    s.window.ui.scroll_into_view(line, stencil_ui::ScrollBlock::Center);
    s.run(300.0);
    s.press("#undo-sign-ins");
    s.run(300.0);
}

fn says_no(s: &mut Screen, no: No) {
    web(&mut s.window.nova).brings.signs.theirs = Some(Box::new(move || Err(Why::Key(no))));
}

/// The question of the system stands there until somebody sends a word.
fn system_waits(s: &mut Screen) -> Sender<()> {
    let (go, waits) = channel::<()>();
    let signs = &mut web(&mut s.window.nova).brings.signs;
    let theirs = signs.theirs.take().unwrap();
    signs.theirs = Some(Box::new(move || {
        waits.recv().unwrap();
        theirs()
    }));
    go
}

fn asked(s: &mut Screen) {
    s.press("#set-passwords");
    s.until("Nova asks", |s| !s.all("#set-signs:not([disabled])").is_empty());
    s.run(100.0);
}

fn signed_at(s: &Screen) -> Vec<String> {
    signed::open_to(&s.window.nova).into_iter().map(|it| it.0).collect()
}

fn whose(s: &Screen) -> &[String] {
    &seen(&s.window.nova).brings.signs.whose
}

#[test]
fn my_passwords_and_sign_ins_come_with_one_yes_and_go_with_undo() {
    let (mut s, _) = begins_with(&["Ada", "Work"]);
    let logins = signed::logins(&mut s.window.nova);
    logins.keep(DOOR, "ada", Secret::new("own-word".into())).unwrap();
    has(
        &mut s,
        &["bread.example", "news.example", "shop.example"],
        &[(DOOR, "ada"), (DOOR, "bob"), ("https://news.example", "ada")],
    );
    opened(&mut s);
    assert_eq!(s.says("#set-passwords .set-name"), "Passwords and sign-ins");
    assert_eq!(s.says("#set-passwords .set-says"), "From Chrome");
    asked(&mut s);
    let says = s.says("#set-passwords-part");
    for it in ["macOS asks you once", "Passkeys stay in Chrome", "your current sign-ins here don't change"] {
        assert!(says.contains(it), "{it}: {says}");
    }
    assert_eq!(s.each(".set-who button"), ["Work", "Ada"], "the one who used it last is first");
    assert!(whose(&s).is_empty() && signed_at(&s).is_empty(), "nothing before I say so");
    s.press("#set-who-1");
    s.press("#set-signs");
    s.until("the tick", |s| !s.all("#set-passwords .set-tick").is_empty());
    assert_eq!(whose(&s), ["Ada"]);
    assert!(s.says("#set-passwords").contains("3 sites, 2 passwords"), "{}", s.says("#set-passwords"));
    assert_eq!(signed_at(&s), ["bread.example", "news.example", "shop.example"]);
    assert_eq!(logins.names(DOOR).unwrap(), ["ada", "bob"]);
    assert!(s.all("#set-passwords-part").is_empty() && !s.all(".set-up").is_empty());
    s.press("#note-undo");
    s.run(300.0);
    assert!(signed_at(&s).is_empty() && s.all("#set-passwords .set-tick").is_empty());
    assert_eq!(logins.names(DOOR).unwrap(), ["ada"], "what I had here stays");
    assert!(logins.names("https://news.example").unwrap().is_empty());
    assert!(!s.text().contains("made-up-word"));
}

/// Another word for the same name, one that I forgot and kept again, and a site where I signed in myself: all of it came after
/// that, and Undo took it too.
#[test]
fn what_i_kept_or_signed_in_to_since_then_is_mine_and_stays() {
    let (mut s, _) = begins_with(&["Ada"]);
    let logins = signed::logins(&mut s.window.nova);
    has(&mut s, &["bread.example", "shop.example"], &[(DOOR, "ada"), (DOOR, "bob"), ("https://news.example", "ada")]);
    opened(&mut s);
    asked(&mut s);
    s.press("#set-signs");
    s.until("the tick", |s| !s.all("#set-passwords .set-tick").is_empty());
    assert_eq!(logins.names(DOOR).unwrap().len(), 2);
    logins.keep(DOOR, "bob", Secret::new("newer-word".into())).unwrap();
    logins.forget("https://news.example", "ada").unwrap();
    logins.keep("https://news.example", "ada", Secret::new("own-word".into())).unwrap();
    let door = "https://shop.example";
    signed::came(&mut s.window.nova, &format!("{door}/home"), Some(door.into()), vec!["auth_token".into()]);
    s.press("#note-undo");
    s.run(300.0);
    assert_eq!(logins.names(DOOR).unwrap(), ["bob"], "the one that I changed");
    assert_eq!(logins.names("https://news.example").unwrap(), ["ada"], "the one that I kept again");
    assert_eq!(signed_at(&s), ["shop.example"], "where I signed in myself");
    assert_eq!(went_out(&s), ["bread.example"]);
}

/// Another window has its own list of sites. What I did there is mine as well, and there it can be undone too.
#[test]
fn what_i_do_in_another_window_counts_too() {
    let (mut s, _) = begins_with(&["Ada"]);
    has(&mut s, &["bread.example", "shop.example"], &[(DOOR, "ada"), (DOOR, "bob")]);
    let keys = std::sync::Arc::new(signed::Memory::default());
    web(&mut s.window.nova).signed.logins = Some(nova_pages::Logins::new(keys.clone()));
    opened(&mut s);
    asked(&mut s);
    s.press("#set-signs");
    s.until("the tick", |s| !s.all("#set-passwords .set-tick").is_empty());
    let mut other = s.second();
    other.run(300.0);
    let logins = nova_pages::Logins::new(keys);
    web(&mut other.window.nova).signed.logins = Some(logins.clone());
    logins.keep(DOOR, "bob", Secret::new("newer-word".into())).unwrap();
    let door = "https://shop.example";
    signed::came(&mut other.window.nova, &format!("{door}/home"), Some(door.into()), vec!["auth_token".into()]);
    general(&mut other);
    assert!(other.text().contains("You can undo the import from Chrome until you quit Nova"), "{}", other.text());
    undone(&mut other);
    s.run(300.0);
    assert_eq!((signed_at(&s), went_out(&other)), (vec!["shop.example".to_owned()], vec!["bread.example"]));
    assert_eq!(logins.names(DOOR).unwrap(), ["bob"]);
    assert!(other.all("#undo-sign-ins").is_empty() && s.all("#set-passwords .set-tick").is_empty());
}

/// The engine kept one of them. It lay there for good, and nobody said so.
#[test]
fn what_the_engine_did_not_let_go_can_be_undone_once_more() {
    let (mut s, _) = begins_with(&["Ada"]);
    has(&mut s, &["bread.example", "shop.example"], &[]);
    opened(&mut s);
    asked(&mut s);
    s.press("#set-signs");
    s.until("the tick", |s| !s.all("#set-passwords .set-tick").is_empty());
    web(&mut s.window.nova).brings.signs.stuck = vec![cookie("shop.example")];
    s.press("#note-undo");
    s.run(300.0);
    assert!(s.window.nova.note().is_some_and(|it| it.contains("Some sign-ins couldn't be removed")), "{}", s.text());
    s.press("#note-undo");
    s.run(300.0);
    assert_eq!(went_out(&s), ["bread.example", "shop.example", "shop.example"]);
    s.key(Key::Escape, PLAIN);
    s.run(600.0);
    general(&mut s);
    assert!(s.all("#undo-sign-ins").is_empty(), "nothing is left to undo");
}

/// A key store that says no for a while.
#[derive(Default)]
struct Shut(signed::Memory, std::sync::atomic::AtomicBool);
impl nova_pages::Keys for Shut {
    fn read(&self, of: &str) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, String> {
        self.0.read(of)
    }
    fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
        if self.1.load(SeqCst) { Err("The keychain is locked.".into()) } else { self.0.write(of, bytes) }
    }
    fn remove(&self, of: &str) -> Result<(), String> {
        if self.1.load(SeqCst) { Err("The keychain is locked.".into()) } else { self.0.remove(of) }
    }
}

/// What came lay there for good after that, and the button was gone.
#[test]
fn an_undo_that_did_not_work_can_be_pressed_again() {
    let (mut s, _) = begins_with(&["Ada"]);
    let keys = std::sync::Arc::new(Shut::default());
    web(&mut s.window.nova).signed.logins = Some(nova_pages::Logins::new(keys.clone()));
    has(&mut s, &["shop.example"], &[(DOOR, "ada"), ("https://news.example", "ada")]);
    opened(&mut s);
    asked(&mut s);
    s.press("#set-signs");
    s.until("the tick", |s| !s.all("#set-passwords .set-tick").is_empty());
    s.key(Key::Escape, PLAIN);
    s.run(600.0);
    general(&mut s);
    keys.1.store(true, SeqCst);
    undone(&mut s);
    let logins = signed::logins(&mut s.window.nova);
    let there = |of: &str| logins.names(of).unwrap().len();
    assert_eq!((there(DOOR), there("https://news.example")), (1, 1));
    assert!(s.text().contains("The keychain is locked."), "{}", s.text());
    keys.1.store(false, SeqCst);
    undone(&mut s);
    assert_eq!((there(DOOR), there("https://news.example")), (0, 0));
    assert!(s.all("#undo-sign-ins").is_empty(), "nothing is left to undo");
}

/// The note goes after a while. In the settings it can be undone until Nova closes.
#[test]
fn what_came_can_be_undone_in_the_settings_too() {
    let (mut s, _) = begins_with(&["Ada"]);
    has(&mut s, &["google.com", "shop.example"], &[]);
    opened(&mut s);
    asked(&mut s);
    assert!(s.all(".set-who").is_empty(), "one person is not asked who they are");
    s.press("#set-signs");
    s.until("the tick", |s| !s.all("#set-passwords .set-tick").is_empty());
    // Google ties a sign-in to the browser that it was made in.
    let says = s.says("#set-passwords");
    assert!(says.contains("2 sites") && says.contains(". Google may ask you to sign in again"), "{says}");
    s.key(Key::Escape, PLAIN);
    s.run(600.0);
    general(&mut s);
    undone(&mut s);
    assert!(signed_at(&s).is_empty() && s.all("#undo-sign-ins").is_empty());
}

#[test]
fn my_no_brings_nothing_and_the_line_says_why_until_i_try_again() {
    let (mut s, _) = begins_with(&["Ada"]);
    says_no(&mut s, No::Denied);
    opened(&mut s);
    asked(&mut s);
    s.press("#set-signs");
    s.until("it says why", |s| s.says("#set-passwords").contains("You declined, so nothing was imported."));
    assert!(signed_at(&s).is_empty() && s.window.nova.way().is_none());
    has(&mut s, &["shop.example"], &[]);
    asked(&mut s);
    assert_eq!(whose(&s).len(), 1, "the system asks only when I press again");
    s.press("#set-signs");
    s.until("the tick", |s| s.says("#set-passwords").contains("1 site"));
    assert_eq!(signed_at(&s), ["shop.example"]);
}

/// What Nova asks is so, whatever I set for my agents.
#[test]
fn the_question_says_what_my_agents_may_do_with_it() {
    let (mut s, _) = begins_with(&["Ada"]);
    for (set, says) in
        [("everywhere", "Agents can use them too."), ("ask", "asks you before"), ("never", "Agents can't use them.")]
    {
        s.window.nova.act(|d| _ = d.set("sign-ins", set));
        opened(&mut s);
        asked(&mut s);
        assert!(s.says("#set-passwords-part").contains(says), "{set}: {}", s.says("#set-passwords-part"));
        s.key(Key::Escape, PLAIN);
        s.run(600.0);
    }
}

/// Touch ID asks when the first password is to be sealed. My no there came after the sign-ins were in, and the line said that
/// nothing was saved.
#[test]
fn a_no_to_the_last_question_brings_nothing_either() {
    let (mut s, _) = begins_with(&["Ada"]);
    has(&mut s, &["shop.example"], &[(DOOR, "ada")]);
    web(&mut s.window.nova).signed.hello.0.push_back(Hello::Closed);
    opened(&mut s);
    asked(&mut s);
    s.press("#set-signs");
    s.until("it says why", |s| s.says("#set-passwords").contains("didn't confirm, so nothing was saved."));
    assert!(web(&mut s.window.nova).brings.signs.took.is_some(), "the engine was not even asked");
    assert!(signed_at(&s).is_empty() && s.window.nova.note().is_none());
    assert!(signed::logins(&mut s.window.nova).names(DOOR).unwrap().is_empty());
}

#[test]
fn without_a_password_nobody_asks_for_my_finger() {
    let (mut s, _) = begins_with(&["Ada"]);
    has(&mut s, &["shop.example"], &[]);
    web(&mut s.window.nova).signed.hello.0.push_back(Hello::Closed);
    opened(&mut s);
    asked(&mut s);
    s.press("#set-signs");
    s.until("the tick", |s| !s.all("#set-passwords .set-tick").is_empty());
    assert_eq!((signed_at(&s), web(&mut s.window.nova).signed.hello.1), (vec!["shop.example".to_owned()], 0));
}

/// The first press is still at work. A second one opened the question anew, and what it brought was lost without a word.
#[test]
fn a_press_while_it_comes_in_does_nothing() {
    let (mut s, _) = begins_with(&["Ada"]);
    has(&mut s, &["shop.example"], &[(DOOR, "ada")]);
    web(&mut s.window.nova).brings.signs.is_slow = true;
    opened(&mut s);
    asked(&mut s);
    s.press("#set-signs");
    s.until("it comes in", |s| s.says("#set-passwords").contains("Importing"));
    s.until("the engine is asked", |s| seen(&s.window.nova).brings.signs.slow.is_some());
    s.press("#set-passwords");
    s.run(300.0);
    assert!(s.all("#set-passwords-part").is_empty() && s.says("#set-passwords").contains("Importing"));
    let there = web(&mut s.window.nova).brings.signs.slow.take().unwrap();
    there();
    s.until("the tick", |s| !s.all("#set-passwords .set-tick").is_empty());
    assert_eq!((signed_at(&s), whose(&s).len()), (vec!["shop.example".to_owned()], 1));
}

/// In another window I changed my mind, and the question still stands in this one.
#[test]
fn turned_off_meanwhile_the_system_is_not_asked() {
    let (mut s, _) = begins_with(&["Ada"]);
    has(&mut s, &["shop.example"], &[]);
    opened(&mut s);
    asked(&mut s);
    let press = s.one("#set-signs");
    s.window.nova.act(|d| _ = d.set("brings", "off"));
    s.press_with(press, stencil_ui::PointerButton::Primary);
    s.run(300.0);
    assert!(whose(&s).is_empty() && signed_at(&s).is_empty());
    assert_eq!(s.says("#set-passwords .set-name"), "Passwords");
}

/// The window of the system stood there already. My yes in it was for what I had turned off meanwhile.
#[test]
fn turned_off_while_the_system_asks_nothing_comes() {
    let (mut s, _) = begins_with(&["Ada"]);
    has(&mut s, &["shop.example"], &[(DOOR, "ada")]);
    let go = system_waits(&mut s);
    opened(&mut s);
    asked(&mut s);
    s.press("#set-signs");
    s.until("the line says so", |s| s.says("#set-passwords").contains("Waiting for macOS"));
    s.window.nova.act(|d| _ = d.set("brings", "off"));
    s.run(100.0);
    go.send(()).unwrap();
    s.until("the line is as without it", |s| s.says("#set-passwords .set-name") == "Passwords");
    std::thread::sleep(std::time::Duration::from_millis(300));
    s.run(300.0);
    assert!(web(&mut s.window.nova).brings.signs.took.is_some(), "the engine was not even asked");
    assert!(signed_at(&s).is_empty() && s.window.nova.note().is_none());
    assert!(signed::logins(&mut s.window.nova).names(DOOR).unwrap().is_empty());
}

/// What Nova does not know as a sign-in came all the same, and what did not come is not kept from me.
#[test]
fn the_line_says_what_came_and_what_did_not() {
    let came = |name: &str| [name, "/", "sid"].map(String::from);
    let none = |site: &str| Came { site: site.into(), address: format!("https://{site}"), marks: vec![] };
    let (mut s, _) = begins_with(&["Ada"]);
    let brings = |s: &mut Screen, took: Took| {
        has(s, &[], &[]);
        web(&mut s.window.nova).brings.signs.took = Some(took);
        opened(s);
        asked(s);
        s.press("#set-signs");
        let tick = |s: &Screen| !s.all("#set-passwords .set-tick").is_empty();
        s.until("it is over", |s| tick(s) || s.says("#set-passwords").contains("Try again"));
        let says = s.says("#set-passwords");
        s.key(Key::Escape, PLAIN);
        s.run(600.0);
        says
    };
    let nothing = brings(&mut s, Took { sites: vec![none("a.example")], ..Took::default() });
    assert!(nothing.contains("No sign-ins found in Chrome."), "{nothing}");
    let kept = brings(&mut s, Took { kept: vec!["a.example".into()], ..Took::default() });
    assert!(kept.contains("You're already signed in here."), "{kept}");
    assert!(s.window.nova.way().is_none(), "there is nothing to undo");
    let sites = vec![none("a.example"), none("b.example")];
    let unknown =
        brings(&mut s, Took { sites, cookies: vec![came("a.example"), came("b.example")], ..Took::default() });
    assert!(unknown.contains("2 sites. Check that you're signed in there"), "{unknown}");
    assert!(signed_at(&s).is_empty() && s.window.nova.way().is_some(), "and it can be undone");
    // The line of the new tab goes with the first that came.
    let (mut s, _) = begins_with(&["Ada"]);
    let marks = vec!["auth_token".into()];
    let sites = vec![Came { marks, ..none("c.example") }];
    let some = brings(&mut s, Took { sites, cookies: vec![came("c.example")], missing: 1, ..Took::default() });
    assert!(some.contains("1 site. Some sites may ask you to sign in again"), "{some}");
}

/// Hello was reset, and the recovery code was not entered yet. What it opens stays, and the line says why it did not come.
#[test]
fn a_password_that_my_recovery_code_opens_does_not_come_from_a_browser() {
    let (mut s, _) = begins_with(&["Ada"]);
    let all = signed::logins(&mut s.window.nova);
    all.keep(DOOR, "ada", Secret::new("newer-word".into())).unwrap();
    all.opens(b"signed by one", &[DOOR.into()]).unwrap();
    assert_eq!(all.seals(&[DOOR.into()]).locked, 1);
    all.code_is_saved(&all.new_code().unwrap().into_words()).unwrap();
    nova_pages::closes();
    has(&mut s, &["c.example"], &[(DOOR, "ada"), (DOOR, "bob")]);
    opened(&mut s);
    asked(&mut s);
    let another = Hello::Signed(zeroize::Zeroizing::new(b"signed by two".to_vec()));
    super::tests::hello(&mut s, [another]);
    web(&mut s.window.nova).signed.hello_holds = Some(Some(false));
    s.press("#set-signs");
    s.until("the tick", |s| !s.all("#set-passwords .set-tick").is_empty());
    let says = s.says("#set-passwords");
    assert!(says.contains("1 site, 1 password. 1 password you saved before needs your recovery code"), "{says}");
}

/// The question of the system still stands there, and the answer to it comes when nobody wants it any more.
#[test]
fn what_i_close_while_the_system_asks_brings_nothing() {
    for closes in ["the line", "the menu"] {
        let (mut s, _) = begins_with(&["Ada"]);
        has(&mut s, &["shop.example"], &[(DOOR, "ada")]);
        let go = system_waits(&mut s);
        opened(&mut s);
        asked(&mut s);
        s.press("#set-signs");
        s.until("the line says so", |s| s.says("#set-passwords").contains("Waiting for macOS"));
        match closes {
            "the line" => s.press("#set-passwords"),
            _ => s.key(Key::Escape, PLAIN),
        }
        s.run(600.0);
        go.send(()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        s.run(300.0);
        assert!(signed_at(&s).is_empty() && s.window.nova.note().is_none(), "{closes}");
        assert!(web(&mut s.window.nova).brings.signs.took.is_some(), "{closes}: the engine was not even asked");
        assert!(signed::logins(&mut s.window.nova).names(DOOR).unwrap().is_empty(), "{closes}");
    }
}

/// Off until the person turns it on: then all is as it was, and nothing speaks of it.
#[test]
fn without_the_switch_passwords_come_over_a_file_and_sites_ask_again() {
    let (mut s, _) = begins_with(&["Ada"]);
    let said = |s: &mut Screen| {
        opened(s);
        s.press("#set-chrome");
        s.run(100.0);
        s.until("the tick", |s| !s.all("#set-chrome .set-tick").is_empty());
        let says = s.says("#set-chrome");
        s.key(Key::Escape, PLAIN);
        s.run(600.0);
        says.contains("sign in to sites again")
    };
    assert!(!said(&mut s), "they come along, so no site has to ask");
    s.window.nova.act(|d| _ = d.set("brings", "off"));
    assert!(said(&mut s));
    opened(&mut s);
    assert_eq!(s.says("#set-passwords .set-name"), "Passwords");
    s.press("#set-passwords");
    s.until("the browser is asked", |s| seen(&s.window.nova).brings.opened.len() == 1);
    s.until("its steps", |s| !s.all(".set-steps").is_empty());
    assert!(s.all("#set-signs").is_empty());
}

/// Whoever does not want to open the key of the browser takes the other way, and stays on it.
#[test]
fn passwords_can_still_come_over_a_file() {
    let (mut s, _) = begins_with(&["Ada"]);
    browser(&s.window.nova.data.join("home"), "Edge", &["Default"], &["https://work.example/"], &[]);
    opened(&mut s);
    asked(&mut s);
    s.press("#set-from-Edge");
    assert_eq!(s.says("#set-passwords .set-says"), "From Edge");
    assert!(!s.all("#set-passwords-part").is_empty(), "it stays open");
    s.press("#set-by-file");
    s.until("Edge is asked", |s| seen(&s.window.nova).brings.opened.len() == 1);
    s.until("its steps", |s| s.says(".set-steps").contains("Export passwords"));
    s.press("#set-from-Chrome");
    s.until("Chrome is asked", |s| seen(&s.window.nova).brings.opened.len() == 2);
    s.until("its steps", |s| s.says(".set-steps").contains("Download file"));
    // Shut and opened again it begins at the beginning.
    s.press("#set-passwords");
    s.run(300.0);
    assert!(s.all("#set-passwords-part").is_empty());
    asked(&mut s);
    assert!(whose(&s).is_empty());
}

/// "Everything" ends with the one question that is left, and nothing of it comes before the answer.
#[test]
fn when_all_browsers_came_the_question_about_the_sign_ins_opens() {
    let (mut s, _) = begins_with(&["Ada"]);
    browser(&s.window.nova.data.join("home"), "Edge", &["Default"], &["https://work.example/"], &[]);
    opened(&mut s);
    s.press("#set-chrome");
    s.until("the tick", |s| !s.all("#set-chrome .set-tick").is_empty());
    s.run(300.0);
    assert!(s.all("#set-passwords-part").is_empty(), "Edge is still to come");
    s.press("#set-all");
    s.until("Nova asks", |s| !s.all("#set-signs").is_empty());
    assert!(marked(&s, "https://work.example/") && whose(&s).is_empty());
}

/// A card and the first question bring the bookmarks alone. Nobody looks at the line of the sign-ins there.
#[test]
fn bookmarks_that_come_from_a_card_open_no_question_about_the_sign_ins() {
    let (mut s, _) = begins_with(&["Ada"]);
    set_up::finds(&mut s.window.nova);
    s.until("Chrome is found", |s| set_up::here(&s.window.nova).next().is_some());
    set_up::takes_all(&mut s.window.nova);
    s.until("it came", |s| marked(s, "https://bread.example/"));
    s.run(300.0);
    assert!(set_up::rests(&s.window.nova) && whose(&s).is_empty());
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "takes pictures"]
fn pictures_of_passwords_and_sign_ins() {
    for frame in ["dusk", "night", "black"] {
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
            let mut shot = |s: &mut Screen, name: &str| {
                s.over_nothing();
                s.run(600.0);
                s.shot(&format!("sign-ins-{name}-{frame}-{wide}"));
            };
            let begins = |people: &[&str]| {
                let (mut s, home) = begins_with(people);
                s.window.ui.set_viewport(wide, high, 2.0);
                s.window.nova.act(|d| _ = d.set("frame", frame));
                (s, home)
            };
            let (mut s, _) = begins(&["Ada"]);
            let sites: Vec<_> = (0..33).map(|n| format!("site{n}.example")).chain(["google.com".into()]).collect();
            let sites: Vec<_> = sites.iter().map(String::as_str).collect();
            let doors: Vec<_> = (0..187).map(|n| format!("https://site{n}.example")).collect();
            let logins: Vec<_> = doors.iter().map(|it| (&**it, "ada")).collect();
            has(&mut s, &sites, &logins);
            let go = system_waits(&mut s);
            opened(&mut s);
            shot(&mut s, "1-menu");
            asked(&mut s);
            shot(&mut s, "2-asks");
            s.press("#set-signs");
            shot(&mut s, "3-system");
            go.send(()).unwrap();
            s.until("the tick", |s| !s.all("#set-passwords .set-tick").is_empty());
            shot(&mut s, "4-came");
            let (mut s, home) =
                begins(&["Ada", "Work", "A name so long that it does not fit into the menu of this window"]);
            browser(&home, "Edge", &["Default"], &["https://work.example/"], &[]);
            says_no(&mut s, No::Denied);
            opened(&mut s);
            asked(&mut s);
            shot(&mut s, "5-whose");
            s.press("#set-signs");
            s.until("it says why", |s| s.says("#set-passwords").contains("Try again"));
            shot(&mut s, "6-no");
        }
    }
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: from the first press to the last one.
#[test]
#[ignore = "a film"]
fn film_of_passwords_and_sign_ins() {
    let (mut s, _) = begins_with(&["Ada"]);
    let sites: Vec<_> = (0..34).map(|n| format!("site{n}.example")).collect();
    let sites: Vec<_> = sites.iter().map(String::as_str).collect();
    has(&mut s, &sites, &[(DOOR, "ada"), ("https://news.example", "ada")]);
    let go = system_waits(&mut s);
    let mut film = Film::of("sign-ins-film", s, "night", (1440, 900), 2);
    // It works beside the window for a moment, and then the film goes on.
    let waits = |film: &mut Film, so: &dyn Fn(&Screen) -> bool| {
        for _ in 0..200 {
            if so(&film.s) {
                return;
            }
            film.rolls(50.0);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("never: {}", film.s.text());
    };
    let taps = |film: &mut Film, what: &str| {
        let it = film.s.one(what);
        film.taps(it);
    };
    film.rolls(700.0);
    taps(&mut film, "#setup-here");
    film.rolls(1100.0);
    taps(&mut film, "#set-chrome");
    waits(&mut film, &|s| !s.all("#set-signs").is_empty());
    film.rolls(1500.0);
    taps(&mut film, "#set-signs");
    film.rolls(1500.0);
    go.send(()).unwrap();
    waits(&mut film, &|s| !s.all("#set-passwords .set-tick").is_empty());
    film.rolls(1800.0);
    film.s.key(Key::Escape, PLAIN);
    film.rolls(800.0);
    film.is_whole();
}
