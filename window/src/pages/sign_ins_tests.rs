//! The passwords and the sign-ins of another browser of this Mac, as a person brings them. The browser is made up, and what the
//! system and Nova's own engine say is said here: no test reaches the keychain or the store of a browser.

use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};

use nova_pages::Secret;
use nova_pages::others::Login;
use nova_pages::signins::{Came, No, SignIns, Took, Why};
use serde_json::json;
use stencil_ui::Key;

use super::look_tests::Film;
use super::set_up_tests::{PLAIN, begins, browser, folder_of, marked, opened};
use super::{seen, signed, web};
use crate::tests::Screen;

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
    let sites = sites.iter().map(came).chain([seen]).collect();
    let signs = &mut web(&mut s.window.nova).brings.signs;
    signs.theirs = Some(Box::new(|| Ok(theirs)));
    signs.took = Some(Took { sites, ..Took::default() });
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
    assert!(says.contains("macOS asks you once") && says.contains("agents can use them"), "{says}");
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
    assert!(says.contains("2 sites") && says.contains("Google may ask you again"), "{says}");
    s.key(Key::Escape, PLAIN);
    s.run(600.0);
    s.press("#settings");
    s.run(300.0);
    let line = s.one("#undo-sign-ins");
    s.window.ui.scroll_into_view(line, stencil_ui::ScrollBlock::Center);
    s.run(300.0);
    s.press("#undo-sign-ins");
    s.run(300.0);
    assert!(signed_at(&s).is_empty() && s.all("#undo-sign-ins").is_empty());
}

#[test]
fn my_no_brings_nothing_and_the_line_says_why_until_i_try_again() {
    let (mut s, _) = begins_with(&["Ada"]);
    says_no(&mut s, No::Denied);
    opened(&mut s);
    asked(&mut s);
    s.press("#set-signs");
    s.until("it says why", |s| s.says("#set-passwords").contains("You said no, so nothing came."));
    assert!(signed_at(&s).is_empty() && s.window.nova.way().is_none());
    has(&mut s, &["shop.example"], &[]);
    asked(&mut s);
    assert_eq!(whose(&s).len(), 1, "the system asks only when I press again");
    s.press("#set-signs");
    s.until("the tick", |s| s.says("#set-passwords").contains("1 site"));
    assert_eq!(signed_at(&s), ["shop.example"]);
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
        s.until("the line says so", |s| s.says("#set-passwords").contains("macOS asks you"));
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
    let counted = |s: &mut Screen| {
        opened(s);
        s.press("#set-chrome");
        s.until("it counts", |s| s.says("#set-chrome").contains("Bring over"));
        let says = s.says("#set-chrome");
        s.key(Key::Escape, PLAIN);
        s.run(600.0);
        says.contains("sign in again")
    };
    assert!(!counted(&mut s), "they come along, so no site has to ask");
    s.window.nova.act(|d| _ = d.set("brings", "off"));
    assert!(counted(&mut s));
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
    s.until("it counts", |s| s.says("#set-chrome").contains("Bring over"));
    s.press("#set-chrome");
    s.until("the tick", |s| !s.all("#set-chrome .set-tick").is_empty());
    s.run(300.0);
    assert!(s.all("#set-passwords-part").is_empty(), "Edge is still to come");
    s.press("#set-all");
    s.until("it counts", |s| s.says("#set-all").contains("bookmark"));
    s.press("#set-all");
    s.until("Nova asks", |s| !s.all("#set-signs").is_empty());
    assert!(marked(&s, "https://work.example/") && whose(&s).is_empty());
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
    taps(&mut film, "#bring-first");
    film.rolls(1100.0);
    taps(&mut film, "#set-chrome");
    waits(&mut film, &|s| s.says("#set-chrome").contains("Bring over"));
    film.rolls(1000.0);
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
