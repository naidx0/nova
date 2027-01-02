//! "Set up this computer" as a person meets it: with browsers that are made up, in a home that is made up.

use std::path::{Path, PathBuf};

use nova_desk::Strip;
use stencil_ui::{InputEvent, Key, Modifiers};

use super::look_tests::Film;
use super::tests::page;
use super::{brings, seen, set_up, signed, web};
use crate::tests::Screen;

pub(super) const PLAIN: Modifiers =
    Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };
const HEAD: &str = "name,url,username,password,note\n";

pub fn folder_of(home: &Path, browser: &str) -> PathBuf {
    home.join(match (browser, cfg!(target_os = "macos")) {
        ("Chrome", true) => "Library/Application Support/Google/Chrome",
        ("Edge", true) => "Library/Application Support/Microsoft Edge",
        (_, true) => "Library/Application Support/BraveSoftware/Brave-Browser",
        ("Chrome", _) => "AppData/Local/Google/Chrome/User Data",
        ("Edge", _) => "AppData/Local/Microsoft/Edge/User Data",
        _ => "AppData/Local/BraveSoftware/Brave-Browser/User Data",
    })
}

/// What it knows lies in the home, and its program stands there too.
pub fn browser(home: &Path, name: &str, who: &[&str], marked: &[&str], used: &[&str]) {
    for one in who {
        let its = folder_of(home, name).join(one);
        std::fs::create_dir_all(&its).unwrap();
        let leaf = |it: &&str| serde_json::json!({"type": "url", "name": format!("{one} {it}"), "url": it});
        let all: Vec<_> = marked.iter().map(leaf).collect();
        let all = serde_json::json!({"roots": {"bookmark_bar": {"children": all}}});
        std::fs::write(its.join("Bookmarks"), all.to_string()).unwrap();
        if used.is_empty() {
            continue;
        }
        _ = std::fs::remove_file(its.join("History"));
        let all = rusqlite::Connection::open(its.join("History")).unwrap();
        all.execute_batch(
            "CREATE TABLE urls (url TEXT, title TEXT, visit_count INTEGER, last_visit_time INTEGER, hidden INTEGER);",
        )
        .unwrap();
        for it in used {
            all.execute("INSERT INTO urls VALUES (?1, 'A page', 9, 13350000000000000, 0)", [it]).unwrap();
        }
    }
    std::fs::create_dir_all(home.join("programs")).unwrap();
    std::fs::write(home.join("programs").join(name), "").unwrap();
}

/// The home of whoever sits here, which `makes` fills.
pub fn at_home(s: &mut Screen, makes: impl FnOnce(&Path)) -> PathBuf {
    let home = s.window.nova.data.join("home");
    std::fs::create_dir_all(home.join("Downloads")).unwrap();
    makes(&home);
    let its = &mut web(&mut s.window.nova).brings;
    (its.home, its.downloads) = (Some(home.clone()), Some(home.join("Downloads")));
    home
}

/// The connections with "Set up this computer", in a home that `makes` fills.
pub(super) fn begins(makes: impl FnOnce(&Path)) -> (Screen, PathBuf) {
    let mut s = Screen::new();
    let home = at_home(&mut s, makes);
    s.press("#connections");
    s.run(400.0);
    (s, home)
}

pub(super) fn opened(s: &mut Screen) {
    if s.all(".shop").is_empty() {
        s.press("#connections");
        s.run(400.0);
    }
    // Where the two halves stand in turn, this is in the one to add from.
    s.every();
    let it = s.one("#setup-here");
    if s.rect(it)[2] == 0.0 {
        s.press("#half-overview");
        s.run(400.0);
    }
    let it = s.one("#setup-here");
    s.window.ui.scroll_into_view(it, stencil_ui::ScrollBlock::Nearest);
    s.run(64.0);
    s.adds("#setup-here");
    s.run(400.0);
    assert!(!s.all(".set-up").is_empty(), "it opened: {}", s.text());
}

pub fn marked(s: &Screen, address: &str) -> bool {
    seen(&s.window.nova).known.is_marked(address)
}

/// One press reads and brings, and the line says what came. Several people in one Chrome are one line.
#[test]
fn one_browser_brings_what_it_has_with_one_press_and_says_what_came() {
    let (mut s, _) = begins(|home| {
        let marked = ["https://bread.example/", "https://bread.example/loaf"];
        browser(
            home,
            "Chrome",
            &["Default", "Profile 1"],
            &marked,
            &["https://news.example/a", "https://news.example/b"],
        );
    });
    opened(&mut s);
    assert!(s.all("#set-all").is_empty(), "with one browser there is nothing more to bring at once");
    assert!(s.all("#set-edge, #set-brave").is_empty(), "who is not here is not in the list");
    assert!(s.says("#set-chrome").contains("Bookmarks and sites"));
    assert!(!marked(&s, "https://bread.example/"), "nothing before the press");
    s.press("#set-chrome");
    s.until("the tick", |s| !s.all("#set-chrome .set-tick").is_empty());
    assert!(s.says("#set-chrome").contains("2 bookmarks, 1 site"), "{}", s.says("#set-chrome"));
    assert!(s.says("#set-chrome").contains("sign in to sites again"), "{}", s.says("#set-chrome"));
    assert!(marked(&s, "https://bread.example/") && marked(&s, "https://bread.example/loaf"));
    assert!(!s.all(".set-up").is_empty(), "it stays open, so that one sees it");
}

/// Who pressed and went on has it all the same.
#[test]
fn what_is_read_when_i_close_it_comes_too() {
    let (mut s, _) = begins(|home| browser(home, "Chrome", &["Default"], &["https://bread.example/"], &[]));
    opened(&mut s);
    s.press("#set-chrome");
    s.key(Key::Escape, PLAIN);
    s.until("it came", |s| marked(s, "https://bread.example/"));
}

#[test]
fn everything_goes_through_all_browsers_that_are_here_and_says_the_sum() {
    let (mut s, home) = begins(|home| {
        browser(home, "Chrome", &["Default"], &["https://bread.example/"], &["https://news.example/"]);
        browser(
            home,
            "Edge",
            &["Default"],
            &["https://work.example/"],
            &["https://news.example/", "https://bank.example/"],
        );
        // What it left behind lies there, and its program is gone.
        browser(home, "Brave", &["Default"], &["https://old.example/"], &[]);
        std::fs::remove_file(home.join("programs/Brave")).unwrap();
    });
    drop(home);
    opened(&mut s);
    assert!(s.says("#set-all").contains("Chrome and Edge"), "{}", s.says("#set-all"));
    assert!(s.all("#set-brave").is_empty());
    s.press("#set-all");
    s.until("all ticks", |s| s.all(".set-tick").len() == 3);
    // A site that both know is one.
    assert!(s.says("#set-all").contains("2 bookmarks, 2 sites"), "{}", s.says("#set-all"));
    assert!(s.says("#set-edge").contains("1 bookmark, 2 sites"));
    assert_eq!(s.says(".set-up").matches("sign in to sites again").count(), 1, "once for all of them");
    assert!(marked(&s, "https://bread.example/") && marked(&s, "https://work.example/"));
    assert!(!marked(&s, "https://old.example/"));
}

#[test]
fn a_browser_that_gives_nothing_says_so_in_its_line_and_one_can_try_again() {
    let (mut s, home) = begins(|home| browser(home, "Chrome", &["Default"], &[], &[]));
    std::fs::write(folder_of(&home, "Chrome").join("Default/Bookmarks"), "not one of these").unwrap();
    opened(&mut s);
    s.press("#set-chrome");
    s.until("it says so", |s| s.says("#set-chrome").contains("could not read"));
    browser(&home, "Chrome", &["Default"], &["https://bread.example/"], &[]);
    std::fs::write(folder_of(&home, "Chrome").join("Default/History"), "not one of these").unwrap();
    s.press("#set-chrome");
    s.until("the tick", |s| !s.all("#set-chrome .set-tick").is_empty());
    assert!(s.says("#set-chrome").contains("1 bookmark"));
    assert!(
        s.says("#set-chrome").contains("Some data couldn't be read. Close the browser and try again"),
        "a tick alone would say too much"
    );
}

/// Its Bookmarks could be read, and there are none.
#[test]
fn a_browser_with_nothing_in_it_says_that_and_is_no_fault() {
    let (mut s, _home) = begins(|home| browser(home, "Chrome", &["Default"], &[], &[]));
    opened(&mut s);
    s.press("#set-chrome");
    s.until("the tick", |s| !s.all("#set-chrome .set-tick").is_empty());
    assert!(s.says("#set-chrome").contains("Nothing found"), "{}", s.says("#set-chrome"));
}

/// "It's not the one I want for sure." Edge is on every Windows, whoever uses it or not. What the person opens their links with
/// stands first, and Edge last unless it is that one. Nobody puts it on a Mac without wanting it.
#[test]
fn the_browser_that_the_person_uses_comes_first() {
    for usual in ["Brave", "Chrome", "Firefox", "Edge"] {
        let (mut s, _) = begins(|home| {
            for it in ["Chrome", "Edge", "Brave"] {
                browser(home, it, &["Default"], &["https://bread.example/"], &[]);
            }
            std::fs::write(home.join("programs/usual"), format!("{usual} Browser")).unwrap();
        });
        opened(&mut s);
        let all = s.each(".set-up .set-name");
        let rest = if cfg!(target_os = "macos") { ["Chrome", "Edge", "Brave"] } else { ["Chrome", "Brave", "Edge"] };
        let first = rest.into_iter().filter(|it| *it == usual);
        assert_eq!(all[1..4], first.chain(rest.into_iter().filter(|it| *it != usual)).collect::<Vec<_>>());
    }
}

/// The sign of a browser comes out of its program. Nothing stands in for one that has none, and the names begin on one edge.
#[test]
fn a_browser_shows_its_own_sign_and_one_that_has_none_only_its_name() {
    let (mut s, _) = begins(|home| {
        browser(home, "Chrome", &["Default"], &["https://bread.example/"], &[]);
        browser(home, "Edge", &["Default"], &["https://bread.example/"], &[]);
        std::fs::write(home.join("programs/Chrome"), [201, 128, 60, 255].repeat(48 * 48)).unwrap();
    });
    opened(&mut s);
    s.until("its own", |s| s.all("#set-chrome .site-mark").len() == 1);
    s.run(1000.0);
    assert_eq!(
        s.each(".set-up .set-name"),
        [
            "Import everything",
            "Chrome",
            "Edge",
            "Passwords",
            "From a file",
            "Import sessions",
            "Another computer",
            "A service",
            "A plugin"
        ]
    );
    assert!(s.all("#set-edge :is(.ico, .site-mark)").is_empty(), "Edge has only its name");
    s.over_nothing();
    s.run(400.0);
    // It is glass, and what shines through from the page is no box of a sign.
    let page = s.one(".shop");
    s.window.ui.set_style(page, "visibility: hidden");
    s.run(300.0);
    let mut begin = vec![];
    for line in s.all(".set-up .set-line") {
        let (row, name) = (s.rect(line), s.part(line, ".set-name"));
        begin.push(s.rect(name)[0]);
        assert_eq!(row[3], 32.0, "as high as a line of a menu");
        if s.window.ui.attr(line, "id").is_none_or(|it| it.text().as_deref() != Some("set-edge")) {
            let [_, y, w, h] = s.bare_sign(line);
            assert_eq!([w, h], [16.0, 16.0]);
            assert!((y + h / 2.0 - row[1] - row[3] / 2.0).abs() <= 0.5);
        }
    }
    begin.dedup();
    assert_eq!(begin.len(), 1, "{begin:?}");
}

/// It has 32 dots, and here each of them is one of the screen. A picture of a site in such dark colours gets a light plate, a
/// program never.
#[test]
fn the_sign_of_a_browser_is_sharp_and_lies_on_nothing() {
    let dot = |n: i32| match (n % 32 - 16).pow(2) + (n / 32 - 16).pow(2) {
        256.. => [0; 4],
        _ if n % 2 == 0 => [20, 30, 90, 255],
        _ => [31, 35, 40, 255],
    };
    let (mut s, _) = begins(|home| {
        browser(home, "Chrome", &["Default"], &["https://bread.example/"], &[]);
        std::fs::write(home.join("programs/Chrome"), (0..32 * 32).flat_map(dot).collect::<Vec<_>>()).unwrap();
    });
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    opened(&mut s);
    s.until("its own", |s| s.all("#set-chrome .site-mark").len() == 1);
    s.over_nothing();
    s.run(1000.0);
    let image = s.image();
    let [x, y, w, h] = s.rect(s.one("#set-chrome .site-mark")).map(|it| (it * 2.0).round() as usize);
    assert_eq!((w, h), (32, 32));
    let seen = |a: usize, b: usize| image.pixels[(y + b) * image.width as usize + x + a].0;
    let row: Vec<_> = (8..24).map(|a| seen(a, 16)[2]).collect();
    assert!(row.as_chunks::<2>().0.iter().all(|[a, b]| a.abs_diff(90) < 4 && b.abs_diff(40) < 4), "{row:?}");
    for (a, b) in [(1, 1), (30, 1), (1, 30), (30, 30)] {
        assert!(seen(a, b)[..3].iter().all(|it| *it < 90), "nothing light behind it: {:?}", seen(a, b));
    }
}

/// Waits until Nova has asked the browser for its page.
fn asked(s: &mut Screen) {
    s.press("#set-passwords");
    s.until("the browser is asked", |s| !seen(&s.window.nova).brings.opened.is_empty());
    s.until("it waits", |s| !s.all("#set-passwords-part").is_empty());
    s.run(100.0);
}

#[test]
fn passwords_come_with_one_press_out_of_the_file_that_i_just_saved_and_then_the_file_is_asked_about() {
    let (mut s, home) = begins(|home| {
        browser(home, "Chrome", &["Default"], &["https://bread.example/"], &[]);
        std::fs::write(
            home.join("Downloads/Old Passwords.csv"),
            format!("{HEAD}Old,https://old.example/,me,old-word,\n"),
        )
        .unwrap();
    });
    let all = signed::logins(&mut s.window.nova);
    opened(&mut s);
    assert!(s.says("#set-passwords").contains("In Chrome"));
    asked(&mut s);
    assert_eq!(seen(&s.window.nova).brings.opened, [("Chrome", "chrome://password-manager/settings")]);
    assert_eq!(s.clipboard().as_deref(), Some("chrome://password-manager/settings"));
    assert!(s.says("#set-passwords-part").contains("Download file"), "{}", s.says("#set-passwords-part"));
    // The person is in Chrome now.
    s.does(InputEvent::WindowFocus(false));
    s.run(300.0);
    assert!(s.all("#set-bring").is_empty(), "what was there before is not offered");
    let file = home.join("Downloads/Chrome Passwords.csv");
    std::fs::write(
        &file,
        format!("{HEAD}Bread,https://bread.example/,ada,made-up-word,\nNews,https://news.example/,ada,other-word,\n"),
    )
    .unwrap();
    s.until("Nova saw it", |s| !s.all("#set-bring").is_empty());
    s.does(InputEvent::WindowFocus(true));
    s.run(300.0);
    let says = s.says("#set-passwords-part");
    assert!(says.contains("2 passwords") && says.contains("Chrome Passwords.csv"), "{says}");
    assert!(all.names("https://bread.example").unwrap().is_empty(), "never by itself");
    s.press("#set-bring");
    s.until("they came", |s| !s.all("#set-passwords .set-tick").is_empty());
    assert_eq!(all.names("https://bread.example").unwrap(), ["ada"]);
    assert!(all.names("https://old.example").unwrap().is_empty());
    assert!(s.says("#set-passwords").contains("2 from Chrome"), "{}", s.says("#set-passwords"));
    assert!(s.says("#set-passwords-part").contains("can read it"), "{}", s.says("#set-passwords-part"));
    assert!(file.exists() && !s.text().contains("made-up-word"));
    s.press("#set-throw");
    s.until("it went", |_| !file.exists());
    s.run(300.0);
    assert!(home.join("Downloads/Old Passwords.csv").exists());
    assert!(s.all("#set-passwords-part").is_empty() && !s.all("#set-passwords .set-tick").is_empty());
}

#[test]
fn a_folder_that_nova_may_not_look_into_leaves_the_file_to_me() {
    let (mut s, _) = begins(|home| browser(home, "Chrome", &["Default"], &["https://bread.example/"], &[]));
    web(&mut s.window.nova).brings.downloads = None;
    opened(&mut s);
    asked(&mut s);
    assert!(
        !s.says("#set-passwords-part")
            .contains("Nova can't show reviews, checks and pull requests until you sign in again."),
        "{}",
        s.says("#set-passwords-part")
    );
    s.press("#set-choose");
    assert_eq!(s.window.nova.take_dialogs().len(), 1);
}

/// Nobody's folder is looked into after the line is shut.
#[test]
fn nova_looks_into_downloads_only_while_the_line_is_open() {
    let (mut s, home) = begins(|home| browser(home, "Chrome", &["Default"], &["https://bread.example/"], &[]));
    opened(&mut s);
    asked(&mut s);
    assert!(set_up::waits(&s.window.nova));
    s.press("#set-passwords");
    s.run(300.0);
    assert!(s.all("#set-passwords-part").is_empty() && !set_up::waits(&s.window.nova));
    asked(&mut s);
    s.key(Key::Escape, PLAIN);
    s.run(600.0);
    assert!(s.all(".set-up").is_empty() && !set_up::waits(&s.window.nova));
    std::fs::write(home.join("Downloads/a.csv"), format!("{HEAD}Bread,https://bread.example/,ada,word,\n")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    s.run(300.0);
    opened(&mut s);
    assert!(s.all("#set-bring").is_empty() && s.says("#set-passwords").contains("In Chrome"));
}

/// It gets higher, and what one points at stays where it is.
#[test]
fn it_stays_on_its_side_while_it_grows_and_nothing_moves_under_the_pointer() {
    for (wide, high, larger) in [(1440.0, 900.0, 100), (480.0, 800.0, 100), (860.0, 700.0, 100), (1440.0, 900.0, 150)] {
        let (mut s, _) = begins(|home| {
            browser(home, "Chrome", &["Default"], &["https://bread.example/"], &["https://news.example/"]);
            browser(home, "Edge", &["Default"], &["https://work.example/"], &[]);
        });
        s.window.ui.set_viewport(wide, high, 1.0);
        s.window.nova.act(|d| d.show_size(larger));
        s.run(600.0);
        opened(&mut s);
        let at = |s: &mut Screen| {
            s.run(400.0);
            let (all, first) = (s.one(".set-up"), s.one("#set-all"));
            let all = s.rect(all);
            assert!(all[1] >= 0.0 && all[1] + all[3] <= high, "{wide}: {all:?}");
            s.every();
            let under = s.one("#setup-here");
            let below = s.rect(under)[1] < all[1];
            // Over what was pressed it grows upwards, so there its last line stays.
            (below, if below { s.rect(first)[1] } else { all[1] + all[3] })
        };
        let before = at(&mut s);
        s.press("#set-all");
        s.until("all ticks", |s| s.all(".set-tick").len() == 3);
        assert_eq!(at(&mut s), before, "{wide}");
        asked(&mut s);
        assert_eq!(at(&mut s), before, "{wide}");
    }
}

/// The one that is chosen stands out in every look.
#[test]
fn the_browser_that_is_chosen_is_lit() {
    let (mut s, _) = begins(|home| {
        browser(home, "Chrome", &["Default"], &["https://bread.example/"], &[]);
        browser(home, "Edge", &["Default"], &["https://bread.example/"], &[]);
    });
    opened(&mut s);
    asked(&mut s);
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.run(600.0);
        let image = s.image();
        // Beside the words, in the middle of each.
        let [chosen, other] = ["#set-from-Chrome", "#set-from-Edge"].map(|it| {
            let it = s.one(it);
            let at = s.rect(it);
            let scale = image.width as f32 / s.window.ui.viewport.w;
            let light = image.pixel(((at[0] + 8.0) * scale) as u32, ((at[1] + at[3] / 2.0) * scale) as u32);
            i32::from(light.rgb().0[0])
        });
        assert!((chosen - other).abs() >= 16, "{look:?}: {chosen} {other}");
    }
}

/// With several browsers one says of which.
#[test]
fn passwords_come_from_the_browser_that_i_choose() {
    let (mut s, _) = begins(|home| {
        browser(home, "Chrome", &["Default"], &["https://bread.example/"], &[]);
        browser(home, "Edge", &["Default"], &["https://bread.example/"], &[]);
    });
    opened(&mut s);
    asked(&mut s);
    s.press("#set-from-Edge");
    s.until("Edge is asked", |s| seen(&s.window.nova).brings.opened.len() == 2);
    assert_eq!(seen(&s.window.nova).brings.opened[1], ("Edge", "edge://wallet/passwords"));
    s.until("its words", |s| s.says("#set-passwords-part").contains("Export passwords"));
}

/// The file with all passwords is a danger while it lies there.
#[test]
fn at_the_next_start_nova_asks_about_the_file_until_i_keep_it() {
    let (mut s, home) = begins(|home| browser(home, "Chrome", &["Default"], &["https://bread.example/"], &[]));
    opened(&mut s);
    asked(&mut s);
    let file = home.join("Downloads/Chrome Passwords.csv");
    std::fs::write(&file, format!("{HEAD}Bread,https://bread.example/,ada,made-up-word,\n")).unwrap();
    s.until("Nova saw it", |s| !s.all("#set-bring").is_empty());
    s.press("#set-bring");
    let note = s.window.nova.data.join("window/passwords-file");
    s.until("it is written down", |_| note.exists());
    let kept = std::fs::read(&note).unwrap();
    assert!(!String::from_utf8_lossy(&kept).contains("made-up-word"));
    // Closed without an answer, and Nova starts again.
    s.key(Key::Escape, PLAIN);
    s.run(600.0);
    let again = |s: &mut Screen| {
        web(&mut s.window.nova).brings = brings::Brings::read(&[("passwords-file".into(), kept.clone())])
    };
    again(&mut s);
    s.until("it asks", |s| !s.all(".sheet:not(.bye) .yes-in").is_empty());
    s.run(300.0);
    assert!(s.says(".yes-line").contains("Chrome Passwords.csv"), "{}", s.says(".yes-line"));
    // An Enter that was meant for something else is no answer.
    s.key(Key::Enter, PLAIN);
    s.run(300.0);
    assert!(file.exists() && !s.all(".sheet:not(.bye) .yes-in").is_empty());
    s.key(Key::Escape, PLAIN);
    s.run(600.0);
    assert!(note.exists(), "Escape is no answer either");
    again(&mut s);
    s.until("it asks again", |s| !s.all(".sheet:not(.bye) .yes-in").is_empty());
    s.run(300.0);
    assert_eq!(s.says("#yes-no"), "Keep");
    s.press("#yes-no");
    s.until("it is forgotten", |_| !note.exists());
    assert!(file.exists());
    // Another file of that name is none of Nova's business.
    std::fs::write(&file, "a letter that is somewhat longer than what was there").unwrap();
    s.run(300.0);
    again(&mut s);
    s.run(300.0);
    std::thread::sleep(std::time::Duration::from_millis(200));
    s.run(300.0);
    assert!(s.all(".sheet:not(.bye) .yes-in").is_empty() && file.exists());
}

/// By key alone, and what else one can bring here.
#[test]
fn the_arrows_go_through_all_lines_and_the_rest_leads_where_it_did() {
    let (mut s, _) = begins(|home| browser(home, "Chrome", &["Default"], &["https://bread.example/"], &[]));
    page(&mut s);
    s.window.nova.act(|d| _ = d.new_tab(Strip::Agent));
    s.run(300.0);
    opened(&mut s);
    assert_eq!(s.window.ui.focused(), Some(s.one("#set-chrome")));
    s.key(Key::Down, PLAIN);
    assert_eq!(s.window.ui.focused(), Some(s.one("#set-passwords")));
    s.key(Key::End, PLAIN);
    assert_eq!(s.window.ui.focused(), Some(s.one("#set-plugin")));
    s.press("#set-plugin");
    s.run(300.0);
    assert_eq!(s.window.nova.take_dialogs().len(), 1);
    opened(&mut s);
    s.press("#set-file");
    s.run(300.0);
    assert_eq!(s.window.nova.take_dialogs().len(), 1);
}

/// Moved here with the menu, from `brings.rs`.
#[test]
fn setup_here_still_offers_pairing_while_a_browser_is_busy() {
    let mut s = Screen::new();
    crate::control::tests::connected(&mut s);
    web(&mut s.window.nova).brings.comes = 1;
    s.run(400.);
    s.adds("#setup-here");
    s.run(300.);
    s.press("#set-computer");
    s.until("pair while importing", |s| !s.all("#join-link").is_empty());
}

/// Somebody with much in two browsers. Their programs are not here, so they have no sign: a picture shows none that is made up.
fn with_much() -> (Screen, PathBuf) {
    let many = |what: &str, n: usize| (0..n).map(|n| format!("https://{what}{n}.example/")).collect::<Vec<_>>();
    let (marked, used, more) = (many("mark", 214), many("site", 90), many("work", 31));
    fn all(of: &[String]) -> Vec<&str> {
        of.iter().map(String::as_str).collect()
    }
    begins(|home| {
        browser(home, "Chrome", &["Default"], &all(&marked), &all(&used));
        browser(home, "Edge", &["Default"], &all(&marked[..12]), &all(&more));
    })
}

/// The browsers of the computer that this runs on, with the signs that come out of their programs: `NOVA_PICTURES=<folder>`.
/// The signs are only in the pictures.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_real_signs_of_the_browsers_here() {
    let folder = PathBuf::from(std::env::var("NOVA_PICTURES").unwrap());
    let (mut s, _) = begins(|home| {
        for name in ["Chrome", "Edge", "Brave"] {
            let Some(program) = nova_pages::programs::place(name) else { continue };
            let sign = nova_pages::programs::sign(&program, 48);
            println!("{name}: {:?}", sign.as_ref().map(|it| it.side));
            browser(home, name, &["Default"], &["https://bread.example/"], &[]);
            std::fs::write(home.join("programs").join(name), sign.map(|it| it.dots).unwrap_or_default()).unwrap();
        }
    });
    for (scale, size) in [(1.0, "1"), (1.5, "1.5"), (2.0, "2"), (6.0, "large")] {
        s.window.ui.set_viewport(720.0, 640.0, scale);
        opened(&mut s);
        s.run(1500.0);
        s.over_nothing();
        s.picture(&folder.join(format!("signs-{size}.png")));
        s.key(Key::Escape, Modifiers::default());
        s.run(500.0);
    }
}

/// What Chrome saves, where one downloads.
fn saves_187(home: &Path) {
    let words: String = (0..187).map(|n| format!("s,https://site{n}.example/,ada,word-{n},\n")).collect();
    std::fs::write(home.join("Downloads/Chrome Passwords.csv"), format!("{HEAD}{words}")).unwrap();
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: the whole way in one film.
#[test]
#[ignore = "a film"]
fn film_of_setting_up_this_computer() {
    for (look, size) in [("night", (1440, 900)), ("night", (480, 800)), ("black", (1440, 900)), ("black", (480, 800))] {
        let (s, home) = with_much();
        let mut film = Film::of(&format!("set-up-film-{look}-{}", size.0), s, look, size, 2);
        // It works beside the window for a moment, and then the film goes on.
        fn waits(film: &mut Film, so: impl Fn(&Screen) -> bool) {
            for _ in 0..200 {
                if so(&film.s) {
                    return;
                }
                film.rolls(50.0);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("never: {}", film.s.text());
        }
        fn taps(film: &mut Film, what: &str) {
            let it = film.s.one(what);
            film.taps(it);
        }
        film.rolls(700.0);
        taps(&mut film, "#setup-here");
        film.rolls(1100.0);
        taps(&mut film, "#set-all");
        waits(&mut film, |s| s.all(".set-tick").len() == 3);
        film.rolls(1300.0);
        taps(&mut film, "#set-passwords");
        waits(&mut film, |s| !s.all("#set-passwords-part").is_empty());
        film.rolls(2000.0);
        saves_187(&home);
        waits(&mut film, |s| !s.all("#set-bring").is_empty());
        film.rolls(1100.0);
        taps(&mut film, "#set-bring");
        waits(&mut film, |s| !s.all("#set-throw").is_empty());
        film.rolls(1500.0);
        taps(&mut film, "#set-throw");
        film.rolls(1200.0);
        film.s.key(Key::Escape, PLAIN);
        film.rolls(1000.0);
        film.is_whole();
    }
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "takes pictures"]
fn pictures_of_setting_up_this_computer() {
    for frame in ["night", "black"] {
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
            let (mut s, home) = with_much();
            s.window.ui.set_viewport(wide, high, 2.0);
            s.window.nova.act(|d| _ = d.set("frame", frame));
            s.run(600.0);
            let mut shot = |s: &mut Screen, name: &str| {
                s.run(400.0);
                s.shot(&format!("set-up-{name}-{frame}-{wide}"));
            };
            opened(&mut s);
            shot(&mut s, "1-menu");
            s.press("#set-all");
            s.until("all ticks", |s| s.all(".set-tick").len() == 3);
            shot(&mut s, "3-came");
            asked(&mut s);
            shot(&mut s, "4-passwords");
            saves_187(&home);
            s.until("Nova saw it", |s| !s.all("#set-bring").is_empty());
            shot(&mut s, "5-seen");
            s.press("#set-bring");
            s.until("they came", |s| !s.all("#set-throw").is_empty());
            shot(&mut s, "6-file");
            s.press("#set-throw");
            shot(&mut s, "7-done");
            s.key(Key::Escape, PLAIN);
            s.run(600.0);
            s.press("#connections");
            s.run(400.0);
            s.adds("#setup-here");
            shot(&mut s, "8-connections");
        }
    }
}

/// The cross of the line that an older Nova had on a new tab was a "Not now", and it stays one.
#[test]
fn who_closed_the_line_of_an_older_nova_is_not_asked_again() {
    let mut s = Screen::new();
    at_home(&mut s, |home| browser(home, "Chrome", &["Default"], &["https://bread.example/"], &[]));
    super::brings::done(&mut s.window.nova);
    offers_quietly(&mut s);
}

/// Nor who has bookmarks of their own here. Whoever comes from an older Nova would meet a question out of nowhere.
#[test]
fn who_has_settled_in_is_not_asked_for_the_bookmarks_of_another_browser() {
    let mut s = Screen::new();
    at_home(&mut s, |home| browser(home, "Chrome", &["Default"], &["https://bread.example/"], &[]));
    super::web(&mut s.window.nova).known.marks("https://own.example/", "My own", true);
    offers_quietly(&mut s);
}

/// Nor who has been to many pages.
#[test]
fn who_has_been_to_twenty_pages_has_settled_in() {
    for (many, asked) in [(19, true), (20, false)] {
        let mut s = Screen::new();
        at_home(&mut s, |home| browser(home, "Chrome", &["Default"], &["https://bread.example/"], &[]));
        let page = |n| nova_pages::others::Page {
            address: format!("https://site{n}.example/"),
            times: 1,
            ..Default::default()
        };
        web(&mut s.window.nova).known.brought((0..many).map(page).collect(), 0);
        // Until the engine has said who is here nothing is left to set up, and the gear leads to the looks.
        s.until("what is left", |s| !s.all("#settings .step-mark").is_empty());
        if !asked {
            offers_quietly(&mut s);
            continue;
        }
        s.press("#settings");
        s.until("who is here", |s| s.says(".card-wide .card-head") == "Import bookmarks and history");
    }
}

/// Its card is there with its button, and it is not the next thing.
fn offers_quietly(s: &mut Screen) {
    s.press("#settings");
    s.until("who is here", |s| !s.all("#card-bookmarks").is_empty());
    assert_ne!(s.says(".card-wide .card-head"), "Import bookmarks and history");
    assert_eq!(s.says("#card-bookmarks .act"), "Import");
}
