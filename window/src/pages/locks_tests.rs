//! How the passwords lie, as one reads it in the list of sites, and the recovery code.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Duration;

use nova_pages::{Hello, Keys, Logins, Secret};
use stencil_ui::Key;
use zeroize::Zeroizing;

use super::set_up_tests::PLAIN;
use super::signed::{self, Memory};
use super::tests::{DOOR, did, forms, hello, me, page, row, says_yes, settles, websites};
use super::{seen, web};
use crate::tests::Screen;

/// The line above the sites.
const LINE: &str = ".site-says";

fn another() -> Hello {
    Hello::Signed(Zeroizing::new(b"what another Hello signs".to_vec()))
}

/// A window over this store, in which these are kept.
fn has(keys: Arc<dyn Keys>, all: &[(&str, &str)]) -> Screen {
    let mut s = Screen::new();
    page(&mut s);
    super::tests::signed(&mut s);
    let logins = Logins::new(keys);
    web(&mut s.window.nova).signed.logins = Some(logins.clone());
    for (door, name) in all {
        logins.keep(door, name, Secret::new("first-word".into())).unwrap();
    }
    let doors: Vec<_> = all.iter().map(|it| (it.0.to_owned(), it.1.to_owned())).collect();
    signed::doors(&mut s.window.nova, &doors);
    s
}

const TWO: [(&str, &str); 2] = [(DOOR, "ada"), ("https://mail.example", "ada")];

fn holds(keys: &dyn Keys, door: &str, words: &str) -> bool {
    String::from_utf8_lossy(&keys.read(door).unwrap().unwrap()).contains(words)
}

fn lists(s: &mut Screen) -> String {
    websites(s);
    settles(s);
    if s.all(LINE).is_empty() { String::new() } else { s.says(LINE) }
}

fn line(s: &mut Screen) -> String {
    settles(s);
    if s.all(LINE).is_empty() { String::new() } else { s.says(LINE) }
}

/// Fills in what is kept for the shop, for which Hello is asked where all is closed.
fn fills(s: &mut Screen) {
    forms(s, &["ada"]);
    s.press(".page-sign .page-way");
    settles(s);
}

fn saves_code(s: &mut Screen) -> String {
    s.press("#save-code");
    let code = s.says(".yes-code");
    assert!(s.says(".yes-line").contains("can't bring them back on another"), "the code alone holds none");
    s.press("#yes-no");
    s.run(600.0);
    settles(s);
    code.trim().to_owned()
}

/// As after a restart: nothing of what was open is there, and Hello is another one or none.
fn after_a_reset(keys: &Arc<Memory>) -> Screen {
    let mut s = has(keys.clone(), &[]);
    let doors = TWO.map(|it| (it.0.to_owned(), it.1.to_owned()));
    signed::doors(&mut s.window.nova, &doors);
    s
}

#[test]
fn one_line_says_how_they_lie_and_what_to_do() {
    let keys = Arc::new(Memory::default());
    let mut s = has(keys.clone(), &TWO);
    web(&mut s.window.nova).signed.has(Some(true));
    let says = lists(&mut s);
    assert!(says.contains("2 saved passwords aren't locked yet."), "{says}");
    hello(&mut s, [Hello::Closed, me()]);
    s.press("#lock-now");
    assert!(s.window.nova.note().is_some_and(|it| it.contains("nothing was locked")));
    assert!(holds(&*keys, DOOR, "first-word"));
    s.press("#lock-now");
    let says = line(&mut s);
    assert!(!holds(&*keys, DOOR, "first-word") && !holds(&*keys, TWO[1].0, "first-word"));
    assert!(says.contains("you need a recovery code") && !says.contains("locked"), "{says}");
    saves_code(&mut s);
    assert_eq!(line(&mut s), "", "all is well");
}

/// The code is made once, and only the person has it. It opens what was locked before Hello was reset, and from then on that
/// one opens it.
#[test]
fn a_recovery_code_opens_them_after_a_reset() {
    let keys = Arc::new(Memory::default());
    let mut s = has(keys.clone(), &TWO);
    hello(&mut s, [me()]);
    fills(&mut s);
    lists(&mut s);
    let code = saves_code(&mut s);
    assert_eq!((code.len(), code.split('-').count()), (29, 5), "{code}");
    assert!(!s.text().contains(&code));
    let all = ["vault", "lock", DOOR, TWO[1].0];
    assert!(!all.iter().any(|it| keys.read(it).unwrap().is_some_and(|it| {
        let says = String::from_utf8_lossy(&it).into_owned();
        says.contains(&code) || says.contains(&code.replace('-', ""))
    })));
    drop(s);

    let mut s = after_a_reset(&keys);
    hello(&mut s, [another()]);
    fills(&mut s);
    assert!(s.window.nova.note().is_some_and(|it| it.contains(if cfg!(target_os = "macos") {
        "can't"
    } else {
        "reset"
    })));
    let says = lists(&mut s);
    assert!(says.contains("Enter recovery code") && !says.contains("Remove"), "{says}");
    s.press("#enter-code");
    let mut typo = code.clone().into_bytes();
    typo[3] = if typo[3] == b'7' { b'8' } else { b'7' };
    s.types(std::str::from_utf8(&typo).unwrap());
    s.key(Key::Enter, PLAIN);
    s.run(64.0);
    assert!(s.says(".yes-line.wrong").contains("typo"));
    let field = s.one("#yes-field");
    assert_eq!(s.window.ui.input_value(field).as_bytes(), typo, "what they typed is still there");
    // One of somebody else, with no typo in it.
    let other = Logins::new(Arc::new(Memory::default()));
    other.opens(b"what Hello signs for them", &[]).unwrap();
    s.instead(&other.new_code().unwrap().into_words());
    hello(&mut s, [another()]);
    s.key(Key::Enter, PLAIN);
    s.run(64.0);
    assert!(s.says(".yes-line.wrong").contains("isn't the code"));
    s.instead(&code.to_lowercase().replace('-', " "));
    hello(&mut s, [another()]);
    s.key(Key::Enter, PLAIN);
    s.run(1500.0);
    assert_eq!((s.all("#yes").len(), line(&mut s)), (0, String::new()), "{}", s.text());
    drop(s);

    // The new Hello alone is enough now, and the code still is one.
    let all = Logins::new(keys);
    let doors = TWO.map(|it| it.0.to_owned());
    all.opens(b"what another Hello signs", &doors).unwrap();
    assert_eq!(all.seals(&doors).stuck, 0);
    assert_eq!(all.code(), nova_pages::Code::Saved);
}

#[test]
fn without_a_code_it_says_plainly_that_they_are_gone() {
    let keys = Arc::new(Memory::default());
    let mut s = has(keys.clone(), &TWO);
    hello(&mut s, [me()]);
    fills(&mut s);
    drop(s);
    let mut s = after_a_reset(&keys);
    hello(&mut s, [another()]);
    fills(&mut s);
    let says = lists(&mut s);
    assert!(says.contains("2 saved passwords can't be opened") && says.contains("Import"), "{says}");
    s.press("#remove-locked");
    assert_eq!(s.says(".yes-title"), "Remove 2 saved passwords?");
    s.press("#yes");
    s.until("they are gone", |_| keys.read(DOOR).unwrap().is_none());
    s.run(1500.0);
    assert_eq!((line(&mut s), signed::keeps_any(&s.window.nova)), (String::new(), false));
}

/// It was taken away in the settings of the system. What is new is not locked for what nobody can open.
#[test]
fn a_lock_whose_key_is_gone_is_used_no_more() {
    let keys = Arc::new(Memory::default());
    let mut s = has(keys.clone(), &TWO);
    hello(&mut s, [me()]);
    fills(&mut s);
    drop(s);
    let anew = |s: &mut Screen, words: &str| {
        row(s);
        s.press("[id='site-shop.example'] [data-does=anew]");
        s.types(words);
        s.key(Key::Enter, PLAIN);
        settles(s);
        s.press("[id='site-shop.example'] .plug-entry");
    };
    let mut s = after_a_reset(&keys);
    web(&mut s.window.nova).signed.hello_holds = Some(Some(false));
    // There is none now.
    hello(&mut s, [Hello::NotThere]);
    anew(&mut s, "second-word");
    assert!(holds(&*keys, DOOR, "second-word"), "nobody could open it");
    // And there is a new one.
    hello(&mut s, [another()]);
    anew(&mut s, "third-word");
    assert!(!holds(&*keys, DOOR, "third-word") && !holds(&*keys, DOOR, "second-word"));
    drop(s);
    let all = Logins::new(keys);
    all.opens(b"what another Hello signs", &[DOOR.into()]).unwrap();
    assert_eq!(all.seals(&[DOOR.into()]).stuck, 0, "it opens");
}

/// Hello says no there, and is at the computer itself all the same.
#[test]
fn over_remote_desktop_nothing_is_said_to_be_gone() {
    let keys = Arc::new(Memory::default());
    let mut s = has(keys.clone(), &TWO);
    hello(&mut s, [me()]);
    fills(&mut s);
    drop(s);
    let mut s = after_a_reset(&keys);
    web(&mut s.window.nova).locks.far = true;
    web(&mut s.window.nova).signed.hello_holds = Some(None);
    hello(&mut s, [Hello::NotThere]);
    fills(&mut s);
    let says = lists(&mut s);
    assert_eq!(says, "Windows Hello doesn't work over Remote Desktop. Your passwords open at the computer itself.");
    assert!(s.all("#remove-locked, #sets-up-hello, #enter-code").is_empty());
    // One more is kept there, and lies open until they are at the computer itself.
    signed::logins(&mut s.window.nova).keep("https://new.example", "ada", Secret::new("first-word".into())).unwrap();
    signed::doors(&mut s.window.nova, &[("https://new.example".into(), "ada".into())]);
    let says = lists(&mut s);
    assert!(says.contains("at the computer itself. 1 saved password isn't locked until then."), "{says}");
    drop(s);
    let mut s = has(Arc::new(Memory::default()), &TWO);
    web(&mut s.window.nova).locks.far = true;
    web(&mut s.window.nova).signed.has(Some(false));
    let says = lists(&mut s);
    assert!(says.contains("over Remote Desktop. 2 saved passwords aren't locked until"), "{says}");
    assert!(s.all("#sets-up-hello").is_empty(), "it is set up, at the computer itself");
}

/// A system that does not answer is no system without Hello.
#[test]
fn a_hello_that_does_not_answer_leaves_one_line_for_all_that_lies_open() {
    let mut s = has(Arc::new(Memory::default()), &TWO);
    web(&mut s.window.nova).signed.has(None);
    let says = lists(&mut s);
    assert!(says.contains("2 saved passwords aren't locked yet.") && says.contains("Lock now"), "{says}");
}

/// Hello was switched off in the settings. What it locked is there, and it can be set up again.
#[test]
fn without_any_hello_the_locked_ones_are_not_said_to_be_lost() {
    for with_code in [false, true] {
        let keys = Arc::new(Memory::default());
        let mut s = has(keys.clone(), &TWO);
        hello(&mut s, [me()]);
        fills(&mut s);
        if with_code {
            lists(&mut s);
            saves_code(&mut s);
        }
        drop(s);
        nova_pages::closes();
        let mut s = after_a_reset(&keys);
        web(&mut s.window.nova).signed.hello_holds = Some(None);
        web(&mut s.window.nova).signed.has(Some(false));
        let says = lists(&mut s);
        assert!(says.contains("to open your") && !s.all("#sets-up-hello").is_empty(), "{says}");
        assert_eq!((s.all("#enter-code").len(), s.all("#remove-locked").len()), (usize::from(with_code), 0), "{says}");
    }
}

/// Copied is not saved: only the person can say that they have it.
#[test]
fn a_code_counts_as_saved_when_the_person_says_so() {
    let mut s = has(Arc::new(Memory::default()), &TWO);
    hello(&mut s, [me()]);
    fills(&mut s);
    lists(&mut s);
    s.press("#save-code");
    s.press("#yes-aside");
    s.key(Key::Escape, PLAIN);
    s.run(600.0);
    assert!(line(&mut s).contains("you need a recovery code"));
    let first = saves_code(&mut s);
    assert_eq!(line(&mut s), "");
    // There is a quiet way to another one, and the first counts until they have that.
    s.press("#new-code");
    assert!(s.says(".yes-line").contains("until you save this one"));
    assert_ne!(s.says(".yes-code").trim(), first);
    s.press("#yes-no");
    s.run(600.0);
    settles(&mut s);
    assert!(s.all(LINE).is_empty() && !s.all("#new-code").is_empty());
}

/// A list of all that was copied leaves it out, where the system has a word for that.
#[test]
fn a_copied_code_says_that_it_is_secret() {
    let it = super::locks::marked("7K3QF");
    let marks = if cfg!(windows) { 3 } else { usize::from(cfg!(target_os = "macos")) };
    assert_eq!((it.text.as_deref(), it.custom.len()), (Some("7K3QF"), marks));
}

/// Hello was reset and the code is lost. That is said at the line and in the question, and both lead on.
#[test]
fn who_does_not_have_the_code_is_told_what_is_left() {
    for asked in [false, true] {
        let keys = Arc::new(Memory::default());
        let mut s = has(keys.clone(), &TWO);
        hello(&mut s, [me()]);
        fills(&mut s);
        lists(&mut s);
        saves_code(&mut s);
        drop(s);
        nova_pages::closes();
        let mut s = after_a_reset(&keys);
        hello(&mut s, [another()]);
        fills(&mut s);
        assert!(!lists(&mut s).contains("Remove"));
        if asked {
            s.press("#enter-code");
            s.press("#yes-aside");
            s.run(600.0);
        } else {
            s.press("#no-code");
        }
        let says = line(&mut s);
        assert!(s.all("#yes").is_empty() && says.contains("2 saved passwords can't be opened"), "{says}");
        assert!(says.contains("Import") && says.contains("Enter recovery code"), "{says}");
        s.press("#remove-locked");
        s.press("#yes");
        s.until("they are gone", |_| keys.read(DOOR).unwrap().is_none());
    }
}

/// The computer was locked between the question and the yes. Then nothing says any more which of them open.
#[test]
fn nothing_is_removed_when_it_was_locked_in_between() {
    let keys = Arc::new(Memory::default());
    let mut s = has(keys.clone(), &TWO);
    hello(&mut s, [me()]);
    fills(&mut s);
    drop(s);
    nova_pages::closes();
    let mut s = after_a_reset(&keys);
    hello(&mut s, [another()]);
    fills(&mut s);
    lists(&mut s);
    s.press("#remove-locked");
    nova_pages::closes();
    web(&mut s.window.nova).signed.hello_holds = Some(Some(false));
    s.press("#yes");
    s.until("why not", |s| !s.all("#yes-close").is_empty());
    assert!(s.says(".yes-title").contains("locked again, so"), "{}", s.says(".yes-title"));
    assert!(TWO.iter().all(|it| keys.read(it.0).unwrap().is_some()));
}

/// The PIN was reset while all is open and nobody has a code. Later nothing would open them, so the new one is asked at once,
/// and once.
#[test]
fn a_key_that_goes_while_all_is_open_is_replaced_when_the_person_is_back() {
    let keys = Arc::new(Memory::default());
    let mut s = has(keys.clone(), &TWO);
    hello(&mut s, [me()]);
    fills(&mut s);
    super::in_front(&mut s.window.nova, true);
    assert_eq!(seen(&s.window.nova).signed.hello.1, 1, "it is there");
    web(&mut s.window.nova).signed.hello_holds = Some(Some(false));
    hello(&mut s, [another()]);
    super::in_front(&mut s.window.nova, true);
    settles(&mut s);
    super::in_front(&mut s.window.nova, true);
    assert_eq!(seen(&s.window.nova).signed.hello.1, 2);
    drop(s);
    nova_pages::closes();
    let all = Logins::new(keys);
    let doors = TWO.map(|it| it.0.to_owned());
    all.opens(b"what another Hello signs", &doors).unwrap();
    assert_eq!(all.seals(&doors).stuck, 0);
}

/// The person was in the settings, or in another window of Nova.
#[test]
fn the_line_is_looked_at_again_when_the_window_comes_to_the_front() {
    let mut s = has(Arc::new(Memory::default()), &TWO);
    web(&mut s.window.nova).signed.has(Some(true));
    assert!(lists(&mut s).contains("2 saved"));
    signed::logins(&mut s.window.nova).keep(DOOR, "bob", Secret::new("first-word".into())).unwrap();
    super::in_front(&mut s.window.nova, true);
    assert!(line(&mut s).contains("3 saved"), "{}", line(&mut s));
}

/// Where nobody says when the person goes, each sign-in asks for them.
#[test]
fn a_computer_that_does_not_say_when_the_person_goes_is_asked_each_time() {
    let mut s = has(Arc::new(Memory::default()), &TWO);
    signed::logins(&mut s.window.nova).hears(false);
    for asked in 1..3 {
        hello(&mut s, [me()]);
        fills(&mut s);
        assert_eq!((seen(&s.window.nova).signed.hello.1, did(&s, "fill ").len()), (asked, asked as usize));
        assert!(!signed::logins(&mut s.window.nova).is_open());
    }
}

/// Passwords of a browser come back after a reset without a code: each that nothing opens is replaced, the number says what
/// came, and the file goes.
#[test]
fn an_import_after_a_reset_brings_them_back() {
    let keys = Arc::new(Memory::default());
    let mut s = has(keys.clone(), &TWO);
    hello(&mut s, [me()]);
    fills(&mut s);
    drop(s);
    nova_pages::closes();
    let mut s = after_a_reset(&keys);
    let file = s.folder().join("passwords.csv");
    std::fs::write(&file, format!("url,username,password\n{DOOR}/,ada,second-word\n")).unwrap();
    super::brings(&mut s.window.nova, file.clone());
    s.until("it asks", |s| !s.all("#yes").is_empty());
    s.run(300.0);
    hello(&mut s, [another()]);
    s.press("#yes");
    s.until("it came", |_| !file.exists());
    settles(&mut s);
    let all = signed::logins(&mut s.window.nova);
    assert_eq!(all.can_keep(DOOR, "ada", &Secret::new("second-word".into())), None, "it is the one that is kept");
    let says = lists(&mut s);
    assert!(says.contains("1 saved password can't be opened"), "{says}");
}

/// The person has a recovery code and did not enter it yet. A file brings nothing in the place of what that opens, and is not
/// deleted, until they say that they do not have the code.
#[test]
fn an_import_leaves_what_my_recovery_code_still_opens() {
    let keys = Arc::new(Memory::default());
    let mut s = has(keys.clone(), &TWO);
    hello(&mut s, [me()]);
    fills(&mut s);
    lists(&mut s);
    saves_code(&mut s);
    drop(s);
    nova_pages::closes();
    let mut s = after_a_reset(&keys);
    let imports = |s: &mut Screen| {
        let file = s.folder().join("passwords.csv");
        std::fs::write(&file, format!("url,username,password\n{DOOR}/,ada,older-word\n")).unwrap();
        super::brings(&mut s.window.nova, file.clone());
        s.until("it asks", |s| !s.all("#yes").is_empty());
        s.run(300.0);
        says_yes(s);
        settles(s);
        file
    };
    hello(&mut s, [another()]);
    let file = imports(&mut s);
    assert!(file.exists(), "what is not here stays there");
    let says = s.window.nova.note().unwrap_or_default().to_owned();
    assert!(
        says.contains("1 password") && says.contains("recovery code. Enter it, then import the file again"),
        "{says}"
    );
    let has = |s: &mut Screen| {
        signed::logins(&mut s.window.nova).can_keep(DOOR, "ada", &Secret::new("older-word".into())).is_none()
    };
    assert!(!has(&mut s));

    lists(&mut s);
    s.press("#no-code");
    s.window.nova.untell();
    let file = imports(&mut s);
    s.until("it is in the bin", |_| !file.exists());
    assert!(has(&mut s));
}

/// Where many are kept an import is over before they are counted, and only the count says that Hello was reset. What to do with the
/// file stands nowhere else, so it is not covered by that.
#[test]
fn what_an_import_says_of_the_file_stays_when_the_count_comes_later() {
    let keys = Arc::new(Memory::default());
    let mut s = has(keys.clone(), &TWO);
    hello(&mut s, [me()]);
    fills(&mut s);
    lists(&mut s);
    saves_code(&mut s);
    drop(s);
    nova_pages::closes();
    let mut s = after_a_reset(&keys);
    let file = s.folder().join("passwords.csv");
    std::fs::write(&file, format!("url,username,password\n{DOOR}/,ada,older-word\n")).unwrap();
    hello(&mut s, [another()]);
    web(&mut s.window.nova).locks.is_counting(true);
    super::brings(&mut s.window.nova, file);
    s.until("it asks", |s| !s.all("#yes").is_empty());
    s.run(300.0);
    says_yes(&mut s);
    let says = |s: &Screen| s.window.nova.note().unwrap_or_default().to_owned();
    let what = "recovery code. Enter it, then import the file again";
    assert!(says(&s).contains(what), "{}", says(&s));
    web(&mut s.window.nova).locks.is_counting(false);
    super::locks::looks(&mut s.window.nova);
    settles(&mut s);
    assert!(says(&s).contains(what), "{}", says(&s));
    lists(&mut s);
    assert_eq!(s.all("#no-code").len(), 1, "the page says all the same that it was reset, and what one can do");
}

/// Nothing says whether the one that was here before opens, so the file is the only place where it is for sure.
#[test]
fn the_file_stays_while_nobody_knows_whether_one_of_them_opens() {
    let keys = Arc::new(Memory::default());
    let mut s = has(keys.clone(), &TWO);
    hello(&mut s, [me()]);
    fills(&mut s);
    drop(s);
    nova_pages::closes();
    let mut s = after_a_reset(&keys);
    let file = s.folder().join("passwords.csv");
    std::fs::write(&file, format!("url,username,password\n{DOOR}/,ada,word\nhttps://new.example/,ada,word\n")).unwrap();
    super::brings(&mut s.window.nova, file.clone());
    s.until("it asks", |s| !s.all("#yes").is_empty());
    s.run(300.0);
    hello(&mut s, [Hello::NoAnswer]);
    s.press("#yes");
    s.until("it came", |s| s.window.nova.note().is_some());
    assert!(s.window.nova.note().is_some_and(|it| it.contains("Keep the file, and import it again later")));
    assert!(file.exists() && keys.read("https://new.example").unwrap().is_some());
}

/// A store that takes its time with everything but the vault itself.
#[derive(Default)]
struct Slow(Memory, AtomicBool);
impl Keys for Slow {
    fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        self.0.read(of)
    }
    fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
        while self.1.load(SeqCst) && of != "vault" {
            std::thread::sleep(Duration::from_millis(2));
        }
        self.0.write(of, bytes)
    }
    fn remove(&self, of: &str) -> Result<(), String> {
        self.0.remove(of)
    }
}

/// Two thousand that came from another browser. The person came to sign in, and the window goes on meanwhile.
#[test]
fn it_fills_in_first_and_locks_what_lay_open_while_the_window_goes_on() {
    let keys = Arc::new(Slow::default());
    let mut s = has(keys.clone(), &TWO);
    let new = |n: usize| nova_pages::others::Login {
        origin: format!("https://s{n}.example"),
        name: "ada".into(),
        secret: Secret::new("first-word".into()),
    };
    let new = signed::logins(&mut s.window.nova).keep_all((0..2_000).map(new).collect(), false).unwrap().new;
    signed::doors(&mut s.window.nova, &new);
    keys.1.store(true, SeqCst);
    hello(&mut s, [me()]);
    forms(&mut s, &["ada"]);
    s.press(".page-sign .page-way");
    assert_eq!(did(&s, "fill ").len(), 1);
    s.run(300.0);
    assert!(holds(&*keys, DOOR, "first-word") && !seen(&s.window.nova).locks.is_done());
    keys.1.store(false, SeqCst);
    settles(&mut s);
    assert!((0..2_000).all(|n| !holds(&*keys, &format!("https://s{n}.example"), "first-word")));
    assert!(!holds(&*keys, DOOR, "first-word"));
}

/// The site took another one while all was closed. Which one is right is the person's word, once one can compare.
#[test]
fn another_password_typed_while_all_was_closed_is_asked_about_when_it_opens() {
    let keys = Arc::new(Memory::default());
    let mut s = has(keys.clone(), &TWO);
    hello(&mut s, [me()]);
    fills(&mut s);
    nova_pages::closes();
    let all = signed::logins(&mut s.window.nova);
    let typed = |words: &str, door: &str| all.can_keep(door, "ada", &Secret::new(words.into()));
    assert_eq!((typed("second-word", DOOR), typed("first-word", TWO[1].0)), (None, None));
    assert!(s.all("#yes").is_empty());
    hello(&mut s, [me()]);
    fills(&mut s);
    assert_eq!(
        (s.says(".yes-title"), s.says(".yes-line")),
        ("Update the password for ada?".into(), "You typed another one at shop.example.".into())
    );
    s.press("#yes");
    s.run(1500.0);
    assert!(s.all("#yes").is_empty(), "the other one is the same as before");
    assert_eq!(typed("second-word", DOOR), None, "it is the one that is kept");
    assert_eq!(typed("first-word", DOOR), Some(true));
}

/// The same, and the person signs in there. Which one is right comes first, and that one is sent, or none.
#[test]
fn a_sign_in_waits_for_the_word_which_password_is_right() {
    for (answer, sent, kept) in [("#yes", 2, "second-word"), ("#yes-no", 2, "first-word"), ("", 1, "first-word")] {
        let keys = Arc::new(Memory::default());
        let mut s = has(keys, &TWO);
        hello(&mut s, [me()]);
        fills(&mut s);
        nova_pages::closes();
        let all = signed::logins(&mut s.window.nova);
        assert_eq!(all.can_keep(DOOR, "ada", &Secret::new("second-word".into())), None);
        hello(&mut s, [me()]);
        fills(&mut s);
        assert_eq!(did(&s, "fill ").len(), 1, "nothing is sent before that");
        assert_eq!(s.says(".yes-title"), "Update the password for ada?");
        if answer.is_empty() {
            s.key(Key::Escape, PLAIN)
        } else {
            s.press(answer)
        };
        s.run(1500.0);
        assert!(s.all("#yes").is_empty(), "it is asked once");
        assert_eq!(did(&s, "fill ").len(), sent, "{answer}");
        // No is no question any more, and what Esc left open is asked at the next one.
        assert_eq!(all.can_keep(DOOR, "ada", &Secret::new(kept.into())), None, "{answer}");
    }
}

/// What was chosen in the window of the system, or nothing.
fn chosen(s: &mut Screen, to: Option<PathBuf>) -> String {
    let (dialog, then) = s.window.nova.take_saves().pop().unwrap();
    then(&mut s.window.nova, to.into_iter().collect());
    s.run(64.0);
    dialog.name.unwrap_or_default()
}

#[test]
fn a_code_can_be_saved_as_a_file_and_is_shown_until_it_is() {
    let keys = Arc::new(Memory::default());
    let mut s = has(keys, &TWO);
    hello(&mut s, [me()]);
    fills(&mut s);
    lists(&mut s);
    s.press("#save-code");
    let code = s.says(".yes-code");
    s.press("#yes");
    assert_eq!(chosen(&mut s, None), "Nova recovery code.txt");
    assert_eq!(s.says(".yes-code"), code, "it is nowhere else");
    s.press("#yes");
    let nowhere = s.folder().join("no-such-folder").join("code.txt");
    chosen(&mut s, Some(nowhere));
    s.until("why not", |s| !s.all(".yes-line.wrong").is_empty());
    assert_eq!(s.says(".yes-code"), code);
    s.press("#yes");
    let file = s.folder().join("code.txt");
    chosen(&mut s, Some(file.clone()));
    s.until("it is there", |s| s.all("#yes").is_empty());
    assert!(std::fs::read_to_string(file).unwrap().contains(code.trim()));
    assert_eq!(line(&mut s), "");
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: each line that can stand there, and the code.
#[test]
#[ignore = "it makes pictures"]
fn pictures_of_how_the_passwords_lie() {
    let wide = [(1440.0, 900.0), (860.0, 800.0), (480.0, 800.0)];
    let shots = |s: &mut Screen, name: &str| {
        for look in ["ultra", "night", "dusk", "black"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.over_nothing();
            s.shots(&format!("lock-{name}-{look}"), &wide, 600.0);
        }
    };
    let keys = Arc::new(Memory::default());
    let mut s = has(keys.clone(), &TWO);
    web(&mut s.window.nova).signed.has(Some(true));
    lists(&mut s);
    shots(&mut s, "1-open");
    web(&mut s.window.nova).signed.has(Some(false));
    shots(&mut s, "2-no-hello");
    web(&mut s.window.nova).signed.has(Some(true));
    hello(&mut s, [me()]);
    lists(&mut s);
    s.press("#lock-now");
    settles(&mut s);
    shots(&mut s, "3-no-code");
    s.press("#save-code");
    shots(&mut s, "4-code");
    s.press("#yes-no");
    s.run(600.0);
    drop(s);
    let mut s = after_a_reset(&keys);
    hello(&mut s, [another()]);
    fills(&mut s);
    lists(&mut s);
    shots(&mut s, "5-reset");
    s.press("#enter-code");
    s.types("7K3QF");
    s.key(Key::Enter, PLAIN);
    shots(&mut s, "6-enter");
    drop(s);
    let keys = Arc::new(Memory::default());
    let mut s = has(keys.clone(), &TWO);
    hello(&mut s, [me()]);
    fills(&mut s);
    drop(s);
    let mut s = after_a_reset(&keys);
    hello(&mut s, [another()]);
    fills(&mut s);
    lists(&mut s);
    shots(&mut s, "7-gone");
    drop(s);
    let mut s = after_a_reset(&keys);
    web(&mut s.window.nova).locks.far = true;
    hello(&mut s, [Hello::NotThere]);
    fills(&mut s);
    lists(&mut s);
    shots(&mut s, "8-far");
    drop(s);
    let mut s = has(Arc::new(Memory::default()), &TWO);
    web(&mut s.window.nova).locks.far = true;
    web(&mut s.window.nova).signed.has(Some(false));
    lists(&mut s);
    shots(&mut s, "9-far-open");
    drop(s);
    nova_pages::closes();
    let keys = Arc::new(Memory::default());
    let mut s = has(keys.clone(), &TWO);
    hello(&mut s, [me()]);
    fills(&mut s);
    lists(&mut s);
    saves_code(&mut s);
    shots(&mut s, "a-all-well");
    s.press("#new-code");
    shots(&mut s, "b-new-code");
    s.press("#yes-no");
    s.run(600.0);
    drop(s);
    nova_pages::closes();
    let mut s = after_a_reset(&keys);
    web(&mut s.window.nova).signed.hello_holds = Some(None);
    web(&mut s.window.nova).signed.has(Some(false));
    lists(&mut s);
    shots(&mut s, "c-no-hello-locked");
    drop(s);
    let mut s = after_a_reset(&keys);
    hello(&mut s, [another()]);
    fills(&mut s);
    lists(&mut s);
    s.press("#no-code");
    shots(&mut s, "d-without-code");
}
